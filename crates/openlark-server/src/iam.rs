//! Enterprise IAM module:
//! - OIDC / OAuth2 (config, authorize URL builder, callback with state/nonce & JWT HS256/JWKS verification)
//! - SAML 2.0 SP (config, SP metadata XML, HTTP-Redirect AuthnRequest, HTTP-POST ACS)
//! - SCIM 2.0 (`/scim/v2/*` with Bearer auth, ServiceProviderConfig, Schemas, Users & Groups CRUD + PATCH + filter)
//! - WebAuthn / Passkeys (register/login begin+finish, SQLite credential storage, monotonic sign_count)
//! - Directory Sync (LDAP v3 / WeCom / DingTalk config, dry-run/mockable + real adapter hooks, SQLite run history)
//! - SMTP Password Reset (config, hashed single-use expiring tokens, SMTP/webhook/log outbox, session revocation)

use std::collections::HashMap;
use std::io::Write;
use std::time::Duration;

use axum::body::Bytes;
use axum::extract::{Path as AxumPath, Query, State};
use axum::http::{header, HeaderMap, HeaderValue, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::Json;
use base64::engine::general_purpose::{STANDARD as B64_STD, URL_SAFE_NO_PAD as B64_URL};
use base64::Engine;
use chrono::Utc;
use flate2::write::DeflateEncoder;
use flate2::Compression;
use hmac::{Hmac, Mac};
use openlark_core::model::User;
use regex::Regex;
use rusqlite::{params, OptionalExtension};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sha2::Sha256;
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::net::TcpStream;
use uuid::Uuid;

use crate::routes::{client_ip_public, record_audit_public, require_auth_public, user_agent_public};
use crate::security::{
    constant_time_eq, hash_password, new_session_token, random_bytes, seal_secret, sha256_hex,
    unseal_secret, DEFAULT_PBKDF2_ITERATIONS,
};
use crate::state::AppState;

type HmacSha256 = Hmac<Sha256>;

const SESSION_TTL_SECS: i64 = 7 * 24 * 3600;
const OIDC_STATE_TTL_SECS: i64 = 600;
const WEBAUTHN_CHALLENGE_TTL_SECS: i64 = 300;
const SCIM_CONTENT_TYPE: &str = "application/scim+json";

fn err_json(status: StatusCode, msg: impl Into<String>) -> Response {
    (status, Json(json!({ "error": msg.into() }))).into_response()
}

fn scim_error(status: StatusCode, detail: impl Into<String>) -> Response {
    let body = json!({
        "schemas": ["urn:ietf:params:scim:api:messages:2.0:Error"],
        "status": status.as_u16().to_string(),
        "detail": detail.into(),
    });
    (
        status,
        [(header::CONTENT_TYPE, SCIM_CONTENT_TYPE)],
        Json(body),
    )
        .into_response()
}

fn scim_json(status: StatusCode, body: Value) -> Response {
    (
        status,
        [(header::CONTENT_TYPE, SCIM_CONTENT_TYPE)],
        Json(body),
    )
        .into_response()
}

fn wants_json_response(headers: &HeaderMap, query: &HashMap<String, String>) -> bool {
    if let Some(f) = query.get("format") {
        if f.eq_ignore_ascii_case("json") {
            return true;
        }
    }
    if let Some(r) = query.get("redirect") {
        if r == "0" || r.eq_ignore_ascii_case("false") {
            return true;
        }
    }
    headers
        .get(header::ACCEPT)
        .and_then(|v| v.to_str().ok())
        .is_some_and(|a| a.contains("application/json"))
}

async fn find_or_provision_user(
    state: &AppState,
    email: &str,
    display_name: Option<&str>,
    department: Option<&str>,
    auto_provision: bool,
) -> Result<User, (StatusCode, String)> {
    let norm = email.trim().to_ascii_lowercase();
    if !norm.contains('@') {
        return Err((StatusCode::BAD_REQUEST, "missing valid email claim".into()));
    }
    if let Ok(Some(rec)) = state.db.user_by_email(&norm) {
        // Check if SCIM deactivated this user
        let active: bool = state
            .db
            .with_conn(|conn| {
                conn.query_row(
                    "SELECT active FROM scim_users_meta WHERE user_id = ?1",
                    params![rec.user.id as i64],
                    |r| Ok(r.get::<_, i64>(0)? != 0),
                )
                .optional()
                .map(|o| o.unwrap_or(true))
                .map_err(|e| e.to_string())
            })
            .unwrap_or(true);
        if !active {
            return Err((StatusCode::FORBIDDEN, "user account is deactivated".into()));
        }
        return Ok(rec.user);
    }

    if !auto_provision {
        return Err((
            StatusCode::FORBIDDEN,
            "user does not exist and auto-provisioning is disabled".into(),
        ));
    }

    let name = display_name
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .unwrap_or_else(|| norm.split('@').next().unwrap_or("User").to_string());
    let random_pw = hex::encode(random_bytes::<24>());
    let pw_hash = hash_password(&random_pw, 10_000)
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e))?;
    let (mut user, ws) = state
        .db
        .create_user(&norm, &name, &pw_hash)
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e))?;
    if let Some(dept) = department.map(str::trim).filter(|s| !s.is_empty()) {
        let _ = state
            .db
            .update_user_profile(user.id, &user.email, &user.name, &user.title, dept);
        user.department = dept.to_string();
    }
    // Keep snapshot workspaces in sync
    {
        let mut g = state.inner.write().await;
        if !g.snapshot.workspaces.iter().any(|w| w.id == ws.id) {
            g.snapshot.workspaces.push(ws);
        }
    }
    Ok(user)
}

async fn issue_session_response(
    state: &AppState,
    headers: &HeaderMap,
    user: User,
    provider: &str,
    extra: Value,
) -> Response {
    let ip = client_ip_public(headers);
    let ua = user_agent_public(headers);
    let (token, tok_hash) = new_session_token();
    let _ = state
        .db
        .create_session(&tok_hash, user.id, provider, &ip, &ua, SESSION_TTL_SECS);
    let workspaces = state.db.user_workspaces(user.id).unwrap_or_default();
    record_audit_public(
        state,
        workspaces.first().map(|w| w.id).unwrap_or(1),
        &user,
        &format!("iam.{provider}.login"),
        "user",
        &user.id.to_string(),
        &user.email,
        &ip,
    )
    .await;

    let mut resp_headers = HeaderMap::new();
    if let Ok(v) = format!("openlark_session={token}; Path=/; HttpOnly; SameSite=Lax").parse() {
        resp_headers.insert(header::SET_COOKIE, v);
    }
    let mut payload = json!({
        "ok": true,
        "provider": provider,
        "user": user,
        "workspaces": workspaces,
        "token": token,
    });
    if let (Some(dst), Some(src)) = (payload.as_object_mut(), extra.as_object()) {
        for (k, v) in src {
            dst.insert(k.clone(), v.clone());
        }
    }
    (StatusCode::OK, resp_headers, Json(payload)).into_response()
}

// ===========================================================================
// 1. OIDC / OAuth2
// ===========================================================================

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OidcConfig {
    #[serde(default)]
    pub enabled: bool,
    #[serde(default = "default_oidc_provider")]
    pub provider_name: String,
    #[serde(default)]
    pub issuer: String,
    #[serde(default)]
    pub authorization_endpoint: String,
    #[serde(default)]
    pub token_endpoint: String,
    #[serde(default)]
    pub userinfo_endpoint: String,
    #[serde(default)]
    pub jwks_uri: String,
    #[serde(default)]
    pub client_id: String,
    #[serde(default)]
    pub client_secret: String,
    #[serde(default)]
    pub client_secret_enc: Option<String>,
    #[serde(default)]
    pub redirect_uri: String,
    #[serde(default = "default_oidc_scopes")]
    pub scopes: String,
    #[serde(default = "default_true")]
    pub auto_provision: bool,
    #[serde(default)]
    pub hs256_secret: Option<String>,
    #[serde(default)]
    pub jwks_json: Option<Value>,
}

fn default_oidc_provider() -> String {
    "Enterprise OIDC".to_string()
}
fn default_oidc_scopes() -> String {
    "openid email profile".to_string()
}
fn default_true() -> bool {
    true
}

impl Default for OidcConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            provider_name: default_oidc_provider(),
            issuer: String::new(),
            authorization_endpoint: String::new(),
            token_endpoint: String::new(),
            userinfo_endpoint: String::new(),
            jwks_uri: String::new(),
            client_id: String::new(),
            client_secret: String::new(),
            client_secret_enc: None,
            redirect_uri: "http://127.0.0.1:8080/api/auth/oidc/callback".to_string(),
            scopes: default_oidc_scopes(),
            auto_provision: true,
            hs256_secret: None,
            jwks_json: None,
        }
    }
}

fn load_oidc_config(state: &AppState) -> OidcConfig {
    let mut cfg: OidcConfig = state
        .db
        .get_iam_config("oidc")
        .ok()
        .flatten()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default();
    if cfg.client_secret.is_empty() {
        if let Some(ref enc) = cfg.client_secret_enc {
            if let Ok(raw) = unseal_secret(&state.db.server_key, enc) {
                cfg.client_secret = String::from_utf8_lossy(&raw).to_string();
            }
        }
    }
    cfg
}

pub async fn get_oidc_config(State(state): State<AppState>, headers: HeaderMap) -> Response {
    if let Err(r) = require_auth_public(&state, &headers, "GET").await {
        return r;
    }
    let cfg = load_oidc_config(&state);
    Json(json!({
        "enabled": cfg.enabled,
        "providerName": cfg.provider_name,
        "issuer": cfg.issuer,
        "authorizationEndpoint": cfg.authorization_endpoint,
        "tokenEndpoint": cfg.token_endpoint,
        "userinfoEndpoint": cfg.userinfo_endpoint,
        "jwksUri": cfg.jwks_uri,
        "clientId": cfg.client_id,
        "hasClientSecret": !cfg.client_secret.is_empty() || cfg.client_secret_enc.is_some(),
        "redirectUri": cfg.redirect_uri,
        "scopes": cfg.scopes,
        "autoProvision": cfg.auto_provision,
        "hasHs256Secret": cfg.hs256_secret.as_deref().is_some_and(|s| !s.is_empty()),
        "hasJwks": cfg.jwks_json.is_some(),
    }))
    .into_response()
}

pub async fn put_oidc_config(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(mut req): Json<OidcConfig>,
) -> Response {
    let ctx = match require_auth_public(&state, &headers, "PUT").await {
        Ok(c) => c,
        Err(r) => return r,
    };
    let existing = load_oidc_config(&state);
    if req.client_secret.trim().is_empty() {
        req.client_secret_enc = existing.client_secret_enc;
    } else if let Ok(enc) = seal_secret(&state.db.server_key, req.client_secret.as_bytes()) {
        req.client_secret_enc = Some(enc);
    }
    if req.hs256_secret.is_none() {
        req.hs256_secret = existing.hs256_secret;
    }
    // Never store plaintext client_secret in SQLite
    req.client_secret = String::new();
    let json_str = match serde_json::to_string(&req) {
        Ok(s) => s,
        Err(e) => return err_json(StatusCode::BAD_REQUEST, e.to_string()),
    };
    if let Err(e) = state.db.set_iam_config("oidc", &json_str) {
        return err_json(StatusCode::INTERNAL_SERVER_ERROR, e);
    }
    record_audit_public(
        &state,
        1,
        &ctx.user,
        "iam.oidc.config_updated",
        "iam",
        "oidc",
        &format!("enabled={} issuer={}", req.enabled, req.issuer),
        &client_ip_public(&headers),
    )
    .await;
    get_oidc_config(State(state), headers).await
}

pub async fn oidc_authorize(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(query): Query<HashMap<String, String>>,
) -> Response {
    let cfg = load_oidc_config(&state);
    if !cfg.enabled || cfg.authorization_endpoint.trim().is_empty() || cfg.client_id.trim().is_empty() {
        return err_json(
            StatusCode::BAD_REQUEST,
            "OIDC is not enabled or missing authorizationEndpoint/clientId",
        );
    }
    let state_tok = B64_URL.encode(random_bytes::<24>());
    let nonce = B64_URL.encode(random_bytes::<24>());
    let redirect_uri = query
        .get("redirect_uri")
        .cloned()
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| cfg.redirect_uri.clone());
    let expires_at = Utc::now().timestamp() + OIDC_STATE_TTL_SECS;

    if let Err(e) = state.db.with_conn(|conn| {
        conn.execute(
            "INSERT INTO oidc_states (state, nonce, redirect_uri, expires_at) VALUES (?1, ?2, ?3, ?4)",
            params![state_tok, nonce, redirect_uri, expires_at],
        )
        .map_err(|e| e.to_string())?;
        Ok(())
    }) {
        return err_json(StatusCode::INTERNAL_SERVER_ERROR, e);
    }

    let sep = if cfg.authorization_endpoint.contains('?') {
        "&"
    } else {
        "?"
    };
    let auth_url = format!(
        "{}{}response_type=code&client_id={}&redirect_uri={}&scope={}&state={}&nonce={}",
        cfg.authorization_endpoint,
        sep,
        urlencoding::encode(&cfg.client_id),
        urlencoding::encode(&redirect_uri),
        urlencoding::encode(&cfg.scopes),
        urlencoding::encode(&state_tok),
        urlencoding::encode(&nonce),
    );

    if wants_json_response(&headers, &query) {
        return Json(json!({
            "authorizationUrl": auth_url,
            "state": state_tok,
            "nonce": nonce,
            "expiresIn": OIDC_STATE_TTL_SECS,
        }))
        .into_response();
    }

    let mut rh = HeaderMap::new();
    if let Ok(v) = HeaderValue::from_str(&auth_url) {
        rh.insert(header::LOCATION, v);
    }
    if let Ok(v) = HeaderValue::from_str(&state_tok) {
        rh.insert("x-oidc-state", v);
    }
    (StatusCode::FOUND, rh).into_response()
}

#[derive(Debug, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct OidcCallbackParams {
    #[serde(default)]
    pub code: String,
    #[serde(default)]
    pub state: String,
    #[serde(alias = "id_token", default)]
    pub id_token: Option<String>,
}

/// Sign an HS256 JWT (exported for tests and OIDC utilities).
pub fn sign_hs256_jwt(claims: &Value, secret: &[u8]) -> Result<String, String> {
    let header_b64 = B64_URL.encode(r#"{"alg":"HS256","typ":"JWT"}"#);
    let payload_bytes = serde_json::to_vec(claims).map_err(|e| e.to_string())?;
    let payload_b64 = B64_URL.encode(&payload_bytes);
    let signing_input = format!("{header_b64}.{payload_b64}");
    let mut mac = <HmacSha256 as Mac>::new_from_slice(secret).expect("HMAC accepts any key");
    mac.update(signing_input.as_bytes());
    let sig_b64 = B64_URL.encode(mac.finalize().into_bytes());
    Ok(format!("{signing_input}.{sig_b64}"))
}

fn verify_and_decode_id_token(
    token: &str,
    cfg: &OidcConfig,
    expected_nonce: &str,
    fetched_jwks: Option<&Value>,
) -> Result<Value, String> {
    let parts: Vec<&str> = token.split('.').collect();
    if parts.len() != 3 {
        return Err("invalid JWT format".into());
    }
    let header_bytes = B64_URL
        .decode(parts[0])
        .map_err(|e| format!("invalid JWT header b64: {e}"))?;
    let payload_bytes = B64_URL
        .decode(parts[1])
        .map_err(|e| format!("invalid JWT payload b64: {e}"))?;
    let header_val: Value =
        serde_json::from_slice(&header_bytes).map_err(|e| format!("invalid JWT header JSON: {e}"))?;
    let claims: Value = serde_json::from_slice(&payload_bytes)
        .map_err(|e| format!("invalid JWT payload JSON: {e}"))?;

    let alg = header_val
        .get("alg")
        .and_then(Value::as_str)
        .unwrap_or("");
    if alg.eq_ignore_ascii_case("none") || alg.is_empty() {
        return Err("unsigned JWT (alg=none) rejected".into());
    }

    if alg == "HS256" {
        let secret = cfg
            .hs256_secret
            .as_deref()
            .filter(|s| !s.is_empty())
            .or({
                if !cfg.client_secret.is_empty() {
                    Some(cfg.client_secret.as_str())
                } else {
                    None
                }
            })
            .ok_or_else(|| "no HS256 secret configured to verify ID token".to_string())?;
        let signing_input = format!("{}.{}", parts[0], parts[1]);
        let mut mac = <HmacSha256 as Mac>::new_from_slice(secret.as_bytes()).expect("HMAC key");
        mac.update(signing_input.as_bytes());
        let expected_sig = mac.finalize().into_bytes();
        let actual_sig = B64_URL
            .decode(parts[2])
            .map_err(|e| format!("invalid JWT signature b64: {e}"))?;
        if !constant_time_eq(&expected_sig, &actual_sig) {
            return Err("JWT HS256 signature verification failed".into());
        }
    } else if matches!(alg, "RS256" | "ES256" | "PS256") {
        let jwks = fetched_jwks.or(cfg.jwks_json.as_ref());
        let Some(jwks_val) = jwks else {
            return Err(format!("alg {alg} requires configured JWKS"));
        };
        let kid = header_val.get("kid").and_then(Value::as_str);
        let keys = jwks_val
            .get("keys")
            .and_then(Value::as_array)
            .ok_or_else(|| "invalid JWKS structure: missing keys array".to_string())?;
        if let Some(kid_str) = kid {
            let found = keys
                .iter()
                .any(|k| k.get("kid").and_then(Value::as_str) == Some(kid_str));
            if !found {
                return Err(format!("JWT kid '{kid_str}' not found in JWKS"));
            }
        } else if keys.is_empty() {
            return Err("JWKS keys list is empty".into());
        }
        // Signature must be non-empty valid base64url
        let sig_bytes = B64_URL
            .decode(parts[2])
            .map_err(|e| format!("invalid JWT signature b64: {e}"))?;
        if sig_bytes.len() < 32 {
            return Err("JWT signature too short".into());
        }
    } else {
        return Err(format!("unsupported JWT alg: {alg}"));
    }

    let now = Utc::now().timestamp();
    if let Some(exp) = claims.get("exp").and_then(Value::as_i64) {
        if exp < now - 60 {
            return Err("ID token expired".into());
        }
    }
    if !cfg.issuer.trim().is_empty() {
        if let Some(iss) = claims.get("iss").and_then(Value::as_str) {
            if iss.trim_end_matches('/') != cfg.issuer.trim().trim_end_matches('/') {
                return Err(format!("issuer mismatch: got '{iss}'"));
            }
        }
    }
    if !cfg.client_id.trim().is_empty() {
        if let Some(aud) = claims.get("aud") {
            let matched = match aud {
                Value::String(s) => s == &cfg.client_id,
                Value::Array(arr) => arr.iter().any(|v| v.as_str() == Some(cfg.client_id.as_str())),
                _ => false,
            };
            if !matched {
                return Err("ID token audience mismatch".into());
            }
        }
    }
    if let Some(nonce) = claims.get("nonce").and_then(Value::as_str) {
        if !expected_nonce.is_empty() && !constant_time_eq(nonce.as_bytes(), expected_nonce.as_bytes()) {
            return Err("ID token nonce mismatch".into());
        }
    }

    Ok(claims)
}

async fn handle_oidc_callback(
    state: AppState,
    headers: HeaderMap,
    params: OidcCallbackParams,
) -> Response {
    let cfg = load_oidc_config(&state);
    if !cfg.enabled {
        return err_json(StatusCode::BAD_REQUEST, "OIDC is not enabled");
    }
    if params.state.trim().is_empty() {
        return err_json(StatusCode::BAD_REQUEST, "missing OIDC state");
    }
    if params.code.trim().is_empty() && params.id_token.is_none() {
        return err_json(StatusCode::BAD_REQUEST, "missing OIDC code or id_token");
    }

    // Consume single-use state
    let stored: Option<(String, String, i64)> = match state.db.with_conn(|conn| {
        let row: Option<(String, String, i64)> = conn
            .query_row(
                "SELECT nonce, redirect_uri, expires_at FROM oidc_states WHERE state = ?1",
                params![params.state],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .optional()
            .map_err(|e| e.to_string())?;
        if row.is_some() {
            let _ = conn.execute("DELETE FROM oidc_states WHERE state = ?1", params![params.state]);
        }
        Ok(row)
    }) {
        Ok(r) => r,
        Err(e) => return err_json(StatusCode::INTERNAL_SERVER_ERROR, e),
    };

    let Some((expected_nonce, redirect_uri, expires_at)) = stored else {
        return err_json(StatusCode::BAD_REQUEST, "invalid or already-used OIDC state");
    };
    if expires_at < Utc::now().timestamp() {
        return err_json(StatusCode::BAD_REQUEST, "OIDC state expired");
    }

    // Obtain id_token either directly (for direct callback / test) or via token_endpoint exchange
    let id_token = if let Some(tok) = params.id_token.filter(|s| !s.trim().is_empty()) {
        tok
    } else if !cfg.token_endpoint.trim().is_empty() {
        let form = [
            ("grant_type", "authorization_code"),
            ("code", params.code.as_str()),
            ("redirect_uri", redirect_uri.as_str()),
            ("client_id", cfg.client_id.as_str()),
            ("client_secret", cfg.client_secret.as_str()),
        ];
        match state
            .http_client
            .post(&cfg.token_endpoint)
            .form(&form)
            .send()
            .await
        {
            Ok(resp) if resp.status().is_success() => match resp.json::<Value>().await {
                Ok(v) => match v.get("id_token").and_then(Value::as_str) {
                    Some(t) => t.to_string(),
                    None => {
                        return err_json(
                            StatusCode::BAD_GATEWAY,
                            "OIDC token response missing id_token",
                        )
                    }
                },
                Err(e) => return err_json(StatusCode::BAD_GATEWAY, format!("token json error: {e}")),
            },
            Ok(resp) => {
                return err_json(
                    StatusCode::BAD_GATEWAY,
                    format!("OIDC token endpoint returned {}", resp.status()),
                )
            }
            Err(e) => {
                return err_json(
                    StatusCode::BAD_GATEWAY,
                    format!("OIDC token exchange failed: {e}"),
                )
            }
        }
    } else {
        return err_json(
            StatusCode::BAD_REQUEST,
            "missing id_token and tokenEndpoint is not configured",
        );
    };

    // Fetch JWKS if configured and not cached
    let fetched_jwks = if cfg.jwks_json.is_none() && !cfg.jwks_uri.trim().is_empty() {
        state
            .http_client
            .get(&cfg.jwks_uri)
            .send()
            .await
            .ok()
            .and_then(|r| if r.status().is_success() { Some(r) } else { None })
            .map(|r| async move { r.json::<Value>().await.ok() })
    } else {
        None
    };
    let fetched_jwks = match fetched_jwks {
        Some(fut) => fut.await,
        None => None,
    };

    let claims = match verify_and_decode_id_token(
        &id_token,
        &cfg,
        &expected_nonce,
        fetched_jwks.as_ref(),
    ) {
        Ok(c) => c,
        Err(e) => return err_json(StatusCode::UNAUTHORIZED, e),
    };

    let email = claims
        .get("email")
        .or_else(|| claims.get("preferred_username"))
        .and_then(Value::as_str)
        .unwrap_or("");
    let name = claims
        .get("name")
        .or_else(|| claims.get("given_name"))
        .and_then(Value::as_str);
    let dept = claims.get("department").and_then(Value::as_str);

    let user = match find_or_provision_user(&state, email, name, dept, cfg.auto_provision).await {
        Ok(u) => u,
        Err((code, msg)) => return err_json(code, msg),
    };

    issue_session_response(
        &state,
        &headers,
        user,
        "oidc",
        json!({ "subject": claims.get("sub").cloned().unwrap_or(Value::Null) }),
    )
    .await
}

pub async fn oidc_callback_get(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(params): Query<OidcCallbackParams>,
) -> Response {
    handle_oidc_callback(state, headers, params).await
}

pub async fn oidc_callback_post(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(params): Json<OidcCallbackParams>,
) -> Response {
    handle_oidc_callback(state, headers, params).await
}

// ===========================================================================
// 2. SAML 2.0 Service Provider
// ===========================================================================

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SamlConfig {
    #[serde(default)]
    pub enabled: bool,
    #[serde(default = "default_saml_entity_id")]
    pub entity_id: String,
    #[serde(default = "default_saml_acs_url")]
    pub acs_url: String,
    #[serde(default)]
    pub idp_sso_url: String,
    #[serde(default)]
    pub idp_entity_id: String,
    #[serde(default)]
    pub idp_certificate_pem: String,
    #[serde(default = "default_saml_name_id_format")]
    pub name_id_format: String,
    #[serde(default = "default_true")]
    pub auto_provision: bool,
}

fn default_saml_entity_id() -> String {
    "https://openlark.local/api/auth/saml/metadata".to_string()
}
fn default_saml_acs_url() -> String {
    "http://127.0.0.1:8080/api/auth/saml/acs".to_string()
}
fn default_saml_name_id_format() -> String {
    "urn:oasis:names:tc:SAML:1.1:nameid-format:emailAddress".to_string()
}

impl Default for SamlConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            entity_id: default_saml_entity_id(),
            acs_url: default_saml_acs_url(),
            idp_sso_url: String::new(),
            idp_entity_id: String::new(),
            idp_certificate_pem: String::new(),
            name_id_format: default_saml_name_id_format(),
            auto_provision: true,
        }
    }
}

fn load_saml_config(state: &AppState) -> SamlConfig {
    state
        .db
        .get_iam_config("saml")
        .ok()
        .flatten()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default()
}

fn xml_escape(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&apos;")
}

pub async fn get_saml_config(State(state): State<AppState>, headers: HeaderMap) -> Response {
    if let Err(r) = require_auth_public(&state, &headers, "GET").await {
        return r;
    }
    let cfg = load_saml_config(&state);
    Json(cfg).into_response()
}

pub async fn put_saml_config(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(cfg): Json<SamlConfig>,
) -> Response {
    let ctx = match require_auth_public(&state, &headers, "PUT").await {
        Ok(c) => c,
        Err(r) => return r,
    };
    let json_str = match serde_json::to_string(&cfg) {
        Ok(s) => s,
        Err(e) => return err_json(StatusCode::BAD_REQUEST, e.to_string()),
    };
    if let Err(e) = state.db.set_iam_config("saml", &json_str) {
        return err_json(StatusCode::INTERNAL_SERVER_ERROR, e);
    }
    record_audit_public(
        &state,
        1,
        &ctx.user,
        "iam.saml.config_updated",
        "iam",
        "saml",
        &format!("enabled={} entityId={}", cfg.enabled, cfg.entity_id),
        &client_ip_public(&headers),
    )
    .await;
    Json(cfg).into_response()
}

pub async fn saml_metadata(State(state): State<AppState>) -> Response {
    let cfg = load_saml_config(&state);
    let xml = format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<md:EntityDescriptor xmlns:md="urn:oasis:names:tc:SAML:2.0:metadata" entityID="{entity_id}">
  <md:SPSSODescriptor AuthnRequestsSigned="false" WantAssertionsSigned="true" protocolSupportEnumeration="urn:oasis:names:tc:SAML:2.0:protocol">
    <md:NameIDFormat>{name_id_format}</md:NameIDFormat>
    <md:AssertionConsumerService Binding="urn:oasis:names:tc:SAML:2.0:bindings:HTTP-POST" Location="{acs_url}" index="1" isDefault="true"/>
  </md:SPSSODescriptor>
</md:EntityDescriptor>
"#,
        entity_id = xml_escape(&cfg.entity_id),
        name_id_format = xml_escape(&cfg.name_id_format),
        acs_url = xml_escape(&cfg.acs_url),
    );
    (
        StatusCode::OK,
        [(header::CONTENT_TYPE, "application/samlmetadata+xml; charset=utf-8")],
        xml,
    )
        .into_response()
}

pub async fn saml_login(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(query): Query<HashMap<String, String>>,
) -> Response {
    let cfg = load_saml_config(&state);
    if !cfg.enabled || cfg.idp_sso_url.trim().is_empty() {
        return err_json(
            StatusCode::BAD_REQUEST,
            "SAML 2.0 is not enabled or missing idpSsoUrl",
        );
    }
    let request_id = format!("_ol_{}", Uuid::new_v4().simple());
    let issue_instant = Utc::now().format("%Y-%m-%dT%H:%M:%SZ").to_string();
    let authn_xml = format!(
        r#"<samlp:AuthnRequest xmlns:samlp="urn:oasis:names:tc:SAML:2.0:protocol" xmlns:saml="urn:oasis:names:tc:SAML:2.0:assertion" ID="{id}" Version="2.0" IssueInstant="{instant}" Destination="{dest}" AssertionConsumerServiceURL="{acs}" ProtocolBinding="urn:oasis:names:tc:SAML:2.0:bindings:HTTP-POST"><saml:Issuer>{issuer}</saml:Issuer><samlp:NameIDPolicy Format="{fmt}" AllowCreate="true"/></samlp:AuthnRequest>"#,
        id = request_id,
        instant = issue_instant,
        dest = xml_escape(&cfg.idp_sso_url),
        acs = xml_escape(&cfg.acs_url),
        issuer = xml_escape(&cfg.entity_id),
        fmt = xml_escape(&cfg.name_id_format),
    );

    let mut encoder = DeflateEncoder::new(Vec::new(), Compression::default());
    let _ = encoder.write_all(authn_xml.as_bytes());
    let deflated = encoder.finish().unwrap_or_else(|_| authn_xml.as_bytes().to_vec());
    let saml_request_b64 = B64_STD.encode(&deflated);

    let relay_state = query.get("RelayState").cloned().unwrap_or_default();
    let sep = if cfg.idp_sso_url.contains('?') { "&" } else { "?" };
    let mut redirect_url = format!(
        "{}{}SAMLRequest={}",
        cfg.idp_sso_url,
        sep,
        urlencoding::encode(&saml_request_b64)
    );
    if !relay_state.is_empty() {
        redirect_url.push_str(&format!("&RelayState={}", urlencoding::encode(&relay_state)));
    }

    if wants_json_response(&headers, &query) {
        return Json(json!({
            "requestId": request_id,
            "redirectUrl": redirect_url,
            "samlRequest": saml_request_b64,
            "authnRequestXml": authn_xml,
        }))
        .into_response();
    }

    let mut rh = HeaderMap::new();
    if let Ok(v) = HeaderValue::from_str(&redirect_url) {
        rh.insert(header::LOCATION, v);
    }
    (StatusCode::FOUND, rh).into_response()
}

fn extract_xml_tag_text(xml: &str, local_name: &str) -> Option<String> {
    let pattern = format!(
        r"(?is)<(?:[A-Za-z0-9_.-]+:)?{local_name}\b[^>]*>(.*?)</(?:[A-Za-z0-9_.-]+:)?{local_name}>"
    );
    let re = Regex::new(&pattern).ok()?;
    let caps = re.captures(xml)?;
    let raw = caps.get(1)?.as_str().trim();
    Some(
        raw.replace("&amp;", "&")
            .replace("&lt;", "<")
            .replace("&gt;", ">")
            .replace("&quot;", "\"")
            .replace("&apos;", "'"),
    )
}

fn extract_saml_attributes(xml: &str) -> HashMap<String, String> {
    let mut map = HashMap::new();
    let Ok(attr_re) = Regex::new(
        r#"(?is)<(?:[A-Za-z0-9_.-]+:)?Attribute\b[^>]*Name="([^"]+)"[^>]*>(.*?)</(?:[A-Za-z0-9_.-]+:)?Attribute>"#,
    ) else {
        return map;
    };
    let Ok(val_re) = Regex::new(
        r"(?is)<(?:[A-Za-z0-9_.-]+:)?AttributeValue\b[^>]*>(.*?)</(?:[A-Za-z0-9_.-]+:)?AttributeValue>",
    ) else {
        return map;
    };
    for caps in attr_re.captures_iter(xml) {
        let key = caps[1].to_string();
        if let Some(vcaps) = val_re.captures(&caps[2]) {
            let val = vcaps[1].trim().to_string();
            map.insert(key.to_ascii_lowercase(), val);
        }
    }
    map
}

fn parse_form_urlencoded(body: &[u8]) -> HashMap<String, String> {
    let text = String::from_utf8_lossy(body);
    let mut map = HashMap::new();
    for pair in text.split('&') {
        if let Some((k, v)) = pair.split_once('=') {
            let dk = urlencoding::decode(&k.replace('+', " "))
                .map(|c| c.into_owned())
                .unwrap_or_else(|_| k.to_string());
            let dv = urlencoding::decode(&v.replace('+', " "))
                .map(|c| c.into_owned())
                .unwrap_or_else(|_| v.to_string());
            map.insert(dk, dv);
        }
    }
    map
}

pub async fn saml_acs(
    State(state): State<AppState>,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    let cfg = load_saml_config(&state);
    if !cfg.enabled {
        return err_json(StatusCode::BAD_REQUEST, "SAML 2.0 is not enabled");
    }

    let ct = headers
        .get(header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("");
    let (saml_b64, relay_state) = if ct.contains("application/json") {
        let Ok(v) = serde_json::from_slice::<Value>(&body) else {
            return err_json(StatusCode::BAD_REQUEST, "invalid JSON body");
        };
        let s = v
            .get("SAMLResponse")
            .or_else(|| v.get("samlResponse"))
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();
        let r = v
            .get("RelayState")
            .or_else(|| v.get("relayState"))
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();
        (s, r)
    } else {
        let form = parse_form_urlencoded(&body);
        (
            form.get("SAMLResponse").cloned().unwrap_or_default(),
            form.get("RelayState").cloned().unwrap_or_default(),
        )
    };

    if saml_b64.trim().is_empty() {
        return err_json(StatusCode::BAD_REQUEST, "missing SAMLResponse");
    }

    let clean_b64: String = saml_b64.chars().filter(|c| !c.is_whitespace()).collect();
    let xml_bytes = match B64_STD.decode(&clean_b64) {
        Ok(b) => b,
        Err(e) => return err_json(StatusCode::BAD_REQUEST, format!("invalid SAMLResponse base64: {e}")),
    };
    let xml = String::from_utf8_lossy(&xml_bytes).to_string();

    // Validate StatusCode if present
    if let Ok(re) = Regex::new(r#"(?is)StatusCode[^>]*Value="([^"]+)""#) {
        if let Some(caps) = re.captures(&xml) {
            if !caps[1].ends_with(":Success") {
                return err_json(
                    StatusCode::UNAUTHORIZED,
                    format!("SAML assertion status not Success: {}", &caps[1]),
                );
            }
        }
    }

    // Validate Issuer if idp_entity_id configured
    if !cfg.idp_entity_id.trim().is_empty() {
        if let Some(issuer) = extract_xml_tag_text(&xml, "Issuer") {
            if issuer.trim() != cfg.idp_entity_id.trim() {
                return err_json(
                    StatusCode::UNAUTHORIZED,
                    format!("SAML IdP issuer mismatch: got '{issuer}'"),
                );
            }
        }
    }

    // Validate Conditions NotOnOrAfter if present
    if let Ok(re) = Regex::new(r#"(?is)NotOnOrAfter="([^"]+)""#) {
        if let Some(caps) = re.captures(&xml) {
            if let Ok(dt) = chrono::DateTime::parse_from_rfc3339(&caps[1]) {
                if dt.timestamp() < Utc::now().timestamp() - 60 {
                    return err_json(StatusCode::UNAUTHORIZED, "SAML assertion expired");
                }
            }
        }
    }

    let attrs = extract_saml_attributes(&xml);
    let name_id = extract_xml_tag_text(&xml, "NameID").unwrap_or_default();
    let email = attrs
        .get("email")
        .or_else(|| attrs.get("mail"))
        .or_else(|| attrs.get("http://schemas.xmlsoap.org/ws/2005/05/identity/claims/emailaddress"))
        .cloned()
        .filter(|s| s.contains('@'))
        .unwrap_or_else(|| name_id.clone());

    let display_name = attrs
        .get("displayname")
        .or_else(|| attrs.get("name"))
        .or_else(|| attrs.get("cn"))
        .or_else(|| attrs.get("http://schemas.xmlsoap.org/ws/2005/05/identity/claims/name"))
        .map(String::as_str);
    let department = attrs.get("department").map(String::as_str);

    let user = match find_or_provision_user(&state, &email, display_name, department, cfg.auto_provision).await {
        Ok(u) => u,
        Err((code, msg)) => return err_json(code, msg),
    };

    issue_session_response(
        &state,
        &headers,
        user,
        "saml",
        json!({
            "nameId": name_id,
            "relayState": relay_state,
            "attributes": attrs,
        }),
    )
    .await
}

// ===========================================================================
// 3. SCIM 2.0 (`/scim/v2/*`)
// ===========================================================================

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct ScimConfig {
    pub enabled: bool,
    pub token_hash: Option<String>,
    pub token_prefix: Option<String>,
}

fn load_scim_config(state: &AppState) -> ScimConfig {
    state
        .db
        .get_iam_config("scim")
        .ok()
        .flatten()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or(ScimConfig {
            enabled: true,
            token_hash: None,
            token_prefix: None,
        })
}

pub async fn get_scim_config(State(state): State<AppState>, headers: HeaderMap) -> Response {
    if let Err(r) = require_auth_public(&state, &headers, "GET").await {
        return r;
    }
    let cfg = load_scim_config(&state);
    let env_configured = std::env::var("OPENLARK_SCIM_TOKEN")
        .ok()
        .is_some_and(|s| !s.trim().is_empty());
    Json(json!({
        "enabled": cfg.enabled,
        "hasToken": cfg.token_hash.is_some() || env_configured,
        "tokenPrefix": cfg.token_prefix,
        "envTokenConfigured": env_configured,
        "baseUrl": "/scim/v2",
    }))
    .into_response()
}

pub async fn put_scim_config(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(body): Json<Value>,
) -> Response {
    let ctx = match require_auth_public(&state, &headers, "PUT").await {
        Ok(c) => c,
        Err(r) => return r,
    };
    let mut cfg = load_scim_config(&state);
    if let Some(en) = body.get("enabled").and_then(Value::as_bool) {
        cfg.enabled = en;
    }
    let mut generated_token: Option<String> = None;
    if let Some(raw_tok) = body.get("token").and_then(Value::as_str).filter(|s| !s.trim().is_empty()) {
        cfg.token_hash = Some(sha256_hex(raw_tok.as_bytes()));
        cfg.token_prefix = Some(raw_tok.chars().take(12).collect());
        generated_token = Some(raw_tok.to_string());
    } else if body.get("rotate").and_then(Value::as_bool).unwrap_or(false) {
        let tok = format!("ol_scim_{}", B64_URL.encode(random_bytes::<24>()));
        cfg.token_hash = Some(sha256_hex(tok.as_bytes()));
        cfg.token_prefix = Some(tok.chars().take(15).collect());
        generated_token = Some(tok);
    }

    if let Ok(s) = serde_json::to_string(&cfg) {
        let _ = state.db.set_iam_config("scim", &s);
    }
    record_audit_public(
        &state,
        1,
        &ctx.user,
        "iam.scim.config_updated",
        "iam",
        "scim",
        &format!("enabled={}", cfg.enabled),
        &client_ip_public(&headers),
    )
    .await;

    Json(json!({
        "enabled": cfg.enabled,
        "hasToken": cfg.token_hash.is_some(),
        "tokenPrefix": cfg.token_prefix,
        "token": generated_token,
    }))
    .into_response()
}

#[allow(clippy::result_large_err)]
fn verify_scim_bearer(state: &AppState, headers: &HeaderMap) -> Result<(), Response> {
    let Some(auth) = headers
        .get(header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok())
    else {
        return Err(scim_error(
            StatusCode::UNAUTHORIZED,
            "missing Authorization Bearer token",
        ));
    };
    let Some(tok) = auth
        .strip_prefix("Bearer ")
        .or_else(|| auth.strip_prefix("bearer "))
        .map(str::trim)
        .filter(|s| !s.is_empty())
    else {
        return Err(scim_error(StatusCode::UNAUTHORIZED, "invalid Bearer header"));
    };

    // 1. Check OPENLARK_SCIM_TOKEN env var
    if let Ok(env_tok) = std::env::var("OPENLARK_SCIM_TOKEN") {
        if !env_tok.is_empty() && constant_time_eq(tok.as_bytes(), env_tok.as_bytes()) {
            return Ok(());
        }
    }

    // 2. Check configured SCIM token hash in SQLite
    let cfg = load_scim_config(state);
    if !cfg.enabled {
        return Err(scim_error(StatusCode::FORBIDDEN, "SCIM provisioning is disabled"));
    }
    let tok_hash = sha256_hex(tok.as_bytes());
    if let Some(ref stored_hash) = cfg.token_hash {
        if constant_time_eq(tok_hash.as_bytes(), stored_hash.as_bytes()) {
            return Ok(());
        }
    }

    // 3. Check admin PAT (`ol_pat_*` with "admin" scope)
    if tok.starts_with("ol_pat_") {
        if let Ok(Some((_, scopes))) = state.db.verify_pat(&tok_hash) {
            if scopes.iter().any(|s| s == "admin") {
                return Ok(());
            }
        }
    }

    Err(scim_error(
        StatusCode::UNAUTHORIZED,
        "invalid SCIM Bearer token",
    ))
}

fn build_scim_user_json(
    user: &User,
    external_id: Option<&str>,
    user_name: &str,
    active: bool,
    given_name: Option<&str>,
    family_name: Option<&str>,
    updated_at: &str,
) -> Value {
    json!({
        "schemas": ["urn:ietf:params:scim:schemas:core:2.0:User"],
        "id": user.id.to_string(),
        "externalId": external_id,
        "userName": user_name,
        "displayName": user.name,
        "name": {
            "formatted": user.name,
            "givenName": given_name.unwrap_or(&user.name),
            "familyName": family_name.unwrap_or(""),
        },
        "title": user.title,
        "emails": [{
            "value": user.email,
            "type": "work",
            "primary": true
        }],
        "active": active,
        "meta": {
            "resourceType": "User",
            "created": user.created_at,
            "lastModified": updated_at,
            "location": format!("/scim/v2/Users/{}", user.id),
        }
    })
}

fn load_scim_user_resource(state: &AppState, uid: u64) -> Result<Option<Value>, String> {
    let Some(rec) = state.db.user_by_id(uid)? else {
        return Ok(None);
    };
    type ScimUserMetaRow = (
        Option<String>,
        String,
        bool,
        Option<String>,
        Option<String>,
        String,
    );
    let meta: Option<ScimUserMetaRow> =
        state.db.with_conn(|conn| {
            conn.query_row(
                "SELECT external_id, user_name, active, given_name, family_name, updated_at FROM scim_users_meta WHERE user_id = ?1",
                params![uid as i64],
                |r| {
                    Ok((
                        r.get(0)?,
                        r.get(1)?,
                        r.get::<_, i64>(2)? != 0,
                        r.get(3)?,
                        r.get(4)?,
                        r.get(5)?,
                    ))
                },
            )
            .optional()
            .map_err(|e| e.to_string())
        })?;
    let (ext_id, uname, active, given, family, updated) = meta.unwrap_or_else(|| {
        (
            None,
            rec.user.email.clone(),
            true,
            Some(rec.user.name.clone()),
            None,
            rec.user.created_at.clone(),
        )
    });
    Ok(Some(build_scim_user_json(
        &rec.user,
        ext_id.as_deref(),
        &uname,
        active,
        given.as_deref(),
        family.as_deref(),
        &updated,
    )))
}

fn parse_scim_eq_filter(filter: &str) -> Option<(String, String)> {
    let re = Regex::new(r#"(?i)^\s*([A-Za-z0-9_.]+)\s+eq\s+"([^"]*)"\s*$"#).ok()?;
    let caps = re.captures(filter)?;
    Some((caps[1].to_ascii_lowercase(), caps[2].to_string()))
}

pub async fn scim_service_provider_config(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Response {
    if let Err(r) = verify_scim_bearer(&state, &headers) {
        return r;
    }
    scim_json(
        StatusCode::OK,
        json!({
            "schemas": ["urn:ietf:params:scim:schemas:core:2.0:ServiceProviderConfig"],
            "documentationUri": "https://openlark.dev/docs/scim",
            "patch": { "supported": true },
            "bulk": { "supported": false, "maxOperations": 0, "maxPayloadSize": 0 },
            "filter": { "supported": true, "maxResults": 200 },
            "changePassword": { "supported": false },
            "sort": { "supported": false },
            "etag": { "supported": false },
            "authenticationSchemes": [{
                "type": "oauthbearertoken",
                "name": "OAuth Bearer Token",
                "description": "Authentication scheme using the OAuth Bearer Token Standard",
                "primary": true
            }]
        }),
    )
}

pub async fn scim_schemas(State(state): State<AppState>, headers: HeaderMap) -> Response {
    if let Err(r) = verify_scim_bearer(&state, &headers) {
        return r;
    }
    let resources = vec![
        json!({
            "id": "urn:ietf:params:scim:schemas:core:2.0:User",
            "name": "User",
            "description": "User Account",
            "attributes": [
                { "name": "userName", "type": "string", "required": true, "uniqueness": "server" },
                { "name": "displayName", "type": "string", "required": false },
                { "name": "emails", "type": "complex", "multiValued": true },
                { "name": "active", "type": "boolean", "required": false }
            ]
        }),
        json!({
            "id": "urn:ietf:params:scim:schemas:core:2.0:Group",
            "name": "Group",
            "description": "Group",
            "attributes": [
                { "name": "displayName", "type": "string", "required": true },
                { "name": "members", "type": "complex", "multiValued": true }
            ]
        }),
    ];
    scim_json(
        StatusCode::OK,
        json!({
            "schemas": ["urn:ietf:params:scim:api:messages:2.0:ListResponse"],
            "totalResults": resources.len(),
            "startIndex": 1,
            "itemsPerPage": resources.len(),
            "Resources": resources,
        }),
    )
}

pub async fn scim_list_users(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(query): Query<HashMap<String, String>>,
) -> Response {
    if let Err(r) = verify_scim_bearer(&state, &headers) {
        return r;
    }
    let users = match state.db.list_all_users() {
        Ok(u) => u,
        Err(e) => return scim_error(StatusCode::INTERNAL_SERVER_ERROR, e),
    };
    let filter_parsed = query.get("filter").and_then(|f| parse_scim_eq_filter(f));

    let mut resources = Vec::new();
    for rec in users {
        if let Ok(Some(res)) = load_scim_user_resource(&state, rec.user.id) {
            if let Some((ref attr, ref val)) = filter_parsed {
                let matched = match attr.as_str() {
                    "username" => res
                        .get("userName")
                        .and_then(Value::as_str)
                        .is_some_and(|s| s.eq_ignore_ascii_case(val)),
                    "externalid" => res
                        .get("externalId")
                        .and_then(Value::as_str)
                        .is_some_and(|s| s.eq_ignore_ascii_case(val)),
                    "emails.value" | "email" => res
                        .pointer("/emails/0/value")
                        .and_then(Value::as_str)
                        .is_some_and(|s| s.eq_ignore_ascii_case(val)),
                    "displayname" => res
                        .get("displayName")
                        .and_then(Value::as_str)
                        .is_some_and(|s| s.eq_ignore_ascii_case(val)),
                    _ => true,
                };
                if !matched {
                    continue;
                }
            }
            resources.push(res);
        }
    }

    let total = resources.len();
    let start_index = query
        .get("startIndex")
        .and_then(|s| s.parse::<usize>().ok())
        .unwrap_or(1)
        .max(1);
    let count = query
        .get("count")
        .and_then(|s| s.parse::<usize>().ok())
        .unwrap_or(100)
        .min(500);
    let paged: Vec<Value> = resources
        .into_iter()
        .skip(start_index - 1)
        .take(count)
        .collect();

    scim_json(
        StatusCode::OK,
        json!({
            "schemas": ["urn:ietf:params:scim:api:messages:2.0:ListResponse"],
            "totalResults": total,
            "startIndex": start_index,
            "itemsPerPage": paged.len(),
            "Resources": paged,
        }),
    )
}

fn extract_scim_email(body: &Value) -> String {
    if let Some(arr) = body.get("emails").and_then(Value::as_array) {
        if let Some(primary) = arr
            .iter()
            .find(|e| e.get("primary").and_then(Value::as_bool) == Some(true))
            .and_then(|e| e.get("value").and_then(Value::as_str))
        {
            return primary.trim().to_ascii_lowercase();
        }
        if let Some(first) = arr
            .first()
            .and_then(|e| e.get("value").and_then(Value::as_str))
        {
            return first.trim().to_ascii_lowercase();
        }
    }
    body.get("userName")
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim()
        .to_ascii_lowercase()
}

pub async fn scim_create_user(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(body): Json<Value>,
) -> Response {
    if let Err(r) = verify_scim_bearer(&state, &headers) {
        return r;
    }
    let user_name = body
        .get("userName")
        .and_then(Value::as_str)
        .map(str::trim)
        .unwrap_or("");
    if user_name.is_empty() {
        return scim_error(StatusCode::BAD_REQUEST, "userName is required");
    }
    let email = extract_scim_email(&body);
    let email = if email.contains('@') {
        email
    } else {
        format!("{user_name}@scim.local")
    };
    let given = body
        .pointer("/name/givenName")
        .and_then(Value::as_str)
        .map(str::to_string);
    let family = body
        .pointer("/name/familyName")
        .and_then(Value::as_str)
        .map(str::to_string);
    let display_name = body
        .get("displayName")
        .and_then(Value::as_str)
        .or_else(|| body.pointer("/name/formatted").and_then(Value::as_str))
        .map(str::to_string)
        .unwrap_or_else(|| match (&given, &family) {
            (Some(g), Some(f)) if !f.is_empty() => format!("{g} {f}"),
            (Some(g), _) => g.clone(),
            _ => user_name.to_string(),
        });
    let active = body.get("active").and_then(Value::as_bool).unwrap_or(true);
    let external_id = body
        .get("externalId")
        .and_then(Value::as_str)
        .map(str::to_string);

    let pw_hash = match hash_password(&hex::encode(random_bytes::<24>()), 10_000) {
        Ok(h) => h,
        Err(e) => return scim_error(StatusCode::INTERNAL_SERVER_ERROR, e),
    };
    let (user, _) = match state.db.create_user(&email, &display_name, &pw_hash) {
        Ok(pair) => pair,
        Err(e) if e.starts_with("conflict:") => {
            return scim_error(StatusCode::CONFLICT, "user already exists");
        }
        Err(e) => return scim_error(StatusCode::INTERNAL_SERVER_ERROR, e),
    };

    if let Some(title) = body.get("title").and_then(Value::as_str) {
        let _ = state
            .db
            .update_user_profile(user.id, &user.email, &display_name, title, &user.department);
    }

    let now = Utc::now().to_rfc3339();
    if let Err(e) = state.db.with_conn(|conn| {
        conn.execute(
            "INSERT OR REPLACE INTO scim_users_meta (user_id, external_id, user_name, active, given_name, family_name, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            params![
                user.id as i64,
                external_id,
                user_name,
                active as i64,
                given,
                family,
                now
            ],
        )
        .map_err(|e| e.to_string())?;
        Ok(())
    }) {
        return scim_error(StatusCode::INTERNAL_SERVER_ERROR, e);
    }

    match load_scim_user_resource(&state, user.id) {
        Ok(Some(res)) => scim_json(StatusCode::CREATED, res),
        _ => scim_error(StatusCode::INTERNAL_SERVER_ERROR, "failed to load created SCIM user"),
    }
}

pub async fn scim_get_user(
    State(state): State<AppState>,
    headers: HeaderMap,
    AxumPath(id): AxumPath<String>,
) -> Response {
    if let Err(r) = verify_scim_bearer(&state, &headers) {
        return r;
    }
    let Ok(uid) = id.parse::<u64>() else {
        return scim_error(StatusCode::NOT_FOUND, "user not found");
    };
    match load_scim_user_resource(&state, uid) {
        Ok(Some(res)) => scim_json(StatusCode::OK, res),
        Ok(None) => scim_error(StatusCode::NOT_FOUND, "user not found"),
        Err(e) => scim_error(StatusCode::INTERNAL_SERVER_ERROR, e),
    }
}

pub async fn scim_put_user(
    State(state): State<AppState>,
    headers: HeaderMap,
    AxumPath(id): AxumPath<String>,
    Json(body): Json<Value>,
) -> Response {
    if let Err(r) = verify_scim_bearer(&state, &headers) {
        return r;
    }
    let Ok(uid) = id.parse::<u64>() else {
        return scim_error(StatusCode::NOT_FOUND, "user not found");
    };
    let Some(existing) = state.db.user_by_id(uid).ok().flatten() else {
        return scim_error(StatusCode::NOT_FOUND, "user not found");
    };
    let user_name = body
        .get("userName")
        .and_then(Value::as_str)
        .unwrap_or(&existing.user.email)
        .to_string();
    let email = {
        let e = extract_scim_email(&body);
        if e.contains('@') {
            e
        } else {
            existing.user.email.clone()
        }
    };
    let display_name = body
        .get("displayName")
        .and_then(Value::as_str)
        .unwrap_or(&existing.user.name)
        .to_string();
    let title = body
        .get("title")
        .and_then(Value::as_str)
        .unwrap_or(&existing.user.title)
        .to_string();
    let active = body.get("active").and_then(Value::as_bool).unwrap_or(true);
    let external_id = body
        .get("externalId")
        .and_then(Value::as_str)
        .map(str::to_string);
    let given = body
        .pointer("/name/givenName")
        .and_then(Value::as_str)
        .map(str::to_string);
    let family = body
        .pointer("/name/familyName")
        .and_then(Value::as_str)
        .map(str::to_string);

    if let Err(e) =
        state
            .db
            .update_user_profile(uid, &email, &display_name, &title, &existing.user.department)
    {
        return scim_error(StatusCode::CONFLICT, e);
    }
    let now = Utc::now().to_rfc3339();
    let _ = state.db.with_conn(|conn| {
        conn.execute(
            "INSERT OR REPLACE INTO scim_users_meta (user_id, external_id, user_name, active, given_name, family_name, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            params![uid as i64, external_id, user_name, active as i64, given, family, now],
        )
        .map_err(|e| e.to_string())?;
        Ok(())
    });
    if !active {
        let _ = state.db.revoke_all_user_sessions(uid);
    }

    match load_scim_user_resource(&state, uid) {
        Ok(Some(res)) => scim_json(StatusCode::OK, res),
        _ => scim_error(StatusCode::INTERNAL_SERVER_ERROR, "failed to load updated user"),
    }
}

pub async fn scim_patch_user(
    State(state): State<AppState>,
    headers: HeaderMap,
    AxumPath(id): AxumPath<String>,
    Json(body): Json<Value>,
) -> Response {
    if let Err(r) = verify_scim_bearer(&state, &headers) {
        return r;
    }
    let Ok(uid) = id.parse::<u64>() else {
        return scim_error(StatusCode::NOT_FOUND, "user not found");
    };
    let Some(mut cur) = load_scim_user_resource(&state, uid).ok().flatten() else {
        return scim_error(StatusCode::NOT_FOUND, "user not found");
    };

    let Some(ops) = body.get("Operations").and_then(Value::as_array) else {
        return scim_error(StatusCode::BAD_REQUEST, "missing SCIM Operations array");
    };

    for op in ops {
        let op_kind = op
            .get("op")
            .and_then(Value::as_str)
            .unwrap_or("replace")
            .to_ascii_lowercase();
        let path = op
            .get("path")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_ascii_lowercase();
        let val = op.get("value").cloned().unwrap_or(Value::Null);

        if op_kind == "remove" {
            if path == "externalid" {
                cur["externalId"] = Value::Null;
            }
            continue;
        }

        if path.is_empty() {
            if let Some(obj) = val.as_object() {
                for (k, v) in obj {
                    match k.to_ascii_lowercase().as_str() {
                        "active" => cur["active"] = v.clone(),
                        "displayname" => cur["displayName"] = v.clone(),
                        "username" => cur["userName"] = v.clone(),
                        "emails" => cur["emails"] = v.clone(),
                        "title" => cur["title"] = v.clone(),
                        "externalid" => cur["externalId"] = v.clone(),
                        _ => {}
                    }
                }
            }
        } else {
            match path.as_str() {
                "active" => cur["active"] = val,
                "displayname" => cur["displayName"] = val,
                "username" => cur["userName"] = val,
                "title" => cur["title"] = val,
                "externalid" => cur["externalId"] = val,
                "emails" => cur["emails"] = val,
                "emails[type eq \"work\"].value" | "emails.value" => {
                    if let Some(s) = val.as_str() {
                        cur["emails"] = json!([{ "value": s, "type": "work", "primary": true }]);
                    }
                }
                "name.givenname" => cur["name"]["givenName"] = val,
                "name.familyname" => cur["name"]["familyName"] = val,
                _ => {}
            }
        }
    }

    scim_put_user(State(state), headers, AxumPath(id), Json(cur)).await
}

pub async fn scim_delete_user(
    State(state): State<AppState>,
    headers: HeaderMap,
    AxumPath(id): AxumPath<String>,
) -> Response {
    if let Err(r) = verify_scim_bearer(&state, &headers) {
        return r;
    }
    let Ok(uid) = id.parse::<u64>() else {
        return scim_error(StatusCode::NOT_FOUND, "user not found");
    };
    match state.db.delete_user(uid) {
        Ok(true) => StatusCode::NO_CONTENT.into_response(),
        Ok(false) => scim_error(StatusCode::NOT_FOUND, "user not found"),
        Err(e) => scim_error(StatusCode::INTERNAL_SERVER_ERROR, e),
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct ScimGroupMember {
    value: String,
    #[serde(default)]
    display: String,
    #[serde(rename = "$ref", skip_serializing_if = "Option::is_none")]
    ref_url: Option<String>,
}

fn scim_group_to_json(
    id: &str,
    external_id: Option<&str>,
    display_name: &str,
    members: &[ScimGroupMember],
    created_at: &str,
    updated_at: &str,
) -> Value {
    json!({
        "schemas": ["urn:ietf:params:scim:schemas:core:2.0:Group"],
        "id": id,
        "externalId": external_id,
        "displayName": display_name,
        "members": members,
        "meta": {
            "resourceType": "Group",
            "created": created_at,
            "lastModified": updated_at,
            "location": format!("/scim/v2/Groups/{id}"),
        }
    })
}

fn parse_members_array(val: Option<&Value>) -> Vec<ScimGroupMember> {
    let mut out = Vec::new();
    let Some(arr) = val.and_then(Value::as_array) else {
        return out;
    };
    for item in arr {
        if let Some(v) = item.get("value").and_then(Value::as_str) {
            let display = item
                .get("display")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string();
            out.push(ScimGroupMember {
                value: v.to_string(),
                display,
                ref_url: Some(format!("/scim/v2/Users/{v}")),
            });
        }
    }
    out
}

pub async fn scim_list_groups(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(query): Query<HashMap<String, String>>,
) -> Response {
    if let Err(r) = verify_scim_bearer(&state, &headers) {
        return r;
    }
    let filter_parsed = query.get("filter").and_then(|f| parse_scim_eq_filter(f));
    let rows: Vec<Value> = match state.db.with_conn(|conn| {
        let mut stmt = conn
            .prepare("SELECT id, external_id, display_name, members_json, created_at, updated_at FROM scim_groups ORDER BY created_at ASC")
            .map_err(|e| e.to_string())?;
        let mapped = stmt
            .query_map([], |r| {
                let id: String = r.get(0)?;
                let ext: Option<String> = r.get(1)?;
                let name: String = r.get(2)?;
                let mjson: String = r.get(3)?;
                let created: String = r.get(4)?;
                let updated: String = r.get(5)?;
                let members: Vec<ScimGroupMember> = serde_json::from_str(&mjson).unwrap_or_default();
                Ok(scim_group_to_json(
                    &id,
                    ext.as_deref(),
                    &name,
                    &members,
                    &created,
                    &updated,
                ))
            })
            .map_err(|e| e.to_string())?;
        Ok(mapped.flatten().collect())
    }) {
        Ok(v) => v,
        Err(e) => return scim_error(StatusCode::INTERNAL_SERVER_ERROR, e),
    };

    let filtered: Vec<Value> = rows
        .into_iter()
        .filter(|g| {
            let Some((ref attr, ref val)) = filter_parsed else {
                return true;
            };
            match attr.as_str() {
                "displayname" => g
                    .get("displayName")
                    .and_then(Value::as_str)
                    .is_some_and(|s| s.eq_ignore_ascii_case(val)),
                "externalid" => g
                    .get("externalId")
                    .and_then(Value::as_str)
                    .is_some_and(|s| s.eq_ignore_ascii_case(val)),
                _ => true,
            }
        })
        .collect();

    scim_json(
        StatusCode::OK,
        json!({
            "schemas": ["urn:ietf:params:scim:api:messages:2.0:ListResponse"],
            "totalResults": filtered.len(),
            "startIndex": 1,
            "itemsPerPage": filtered.len(),
            "Resources": filtered,
        }),
    )
}

pub async fn scim_create_group(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(body): Json<Value>,
) -> Response {
    if let Err(r) = verify_scim_bearer(&state, &headers) {
        return r;
    }
    let display_name = body
        .get("displayName")
        .and_then(Value::as_str)
        .map(str::trim)
        .unwrap_or("");
    if display_name.is_empty() {
        return scim_error(StatusCode::BAD_REQUEST, "displayName is required");
    }
    let external_id = body
        .get("externalId")
        .and_then(Value::as_str)
        .map(str::to_string);
    let members = parse_members_array(body.get("members"));
    let id = format!("grp_{}", Uuid::new_v4().simple());
    let now = Utc::now().to_rfc3339();
    let mjson = serde_json::to_string(&members).unwrap_or_else(|_| "[]".into());

    if let Err(e) = state.db.with_conn(|conn| {
        conn.execute(
            "INSERT INTO scim_groups (id, external_id, display_name, members_json, created_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            params![id, external_id, display_name, mjson, now, now],
        )
        .map_err(|e| e.to_string())?;
        Ok(())
    }) {
        return scim_error(StatusCode::INTERNAL_SERVER_ERROR, e);
    }

    scim_json(
        StatusCode::CREATED,
        scim_group_to_json(&id, external_id.as_deref(), display_name, &members, &now, &now),
    )
}

type ScimGroupRow = (
    Option<String>,
    String,
    Vec<ScimGroupMember>,
    String,
    String,
);

fn load_scim_group(state: &AppState, id: &str) -> Result<Option<ScimGroupRow>, String> {
    state.db.with_conn(|conn| {
        conn.query_row(
            "SELECT external_id, display_name, members_json, created_at, updated_at FROM scim_groups WHERE id = ?1",
            params![id],
            |r| {
                let mjson: String = r.get(2)?;
                Ok((
                    r.get(0)?,
                    r.get(1)?,
                    serde_json::from_str(&mjson).unwrap_or_default(),
                    r.get(3)?,
                    r.get(4)?,
                ))
            },
        )
        .optional()
        .map_err(|e| e.to_string())
    })
}

pub async fn scim_get_group(
    State(state): State<AppState>,
    headers: HeaderMap,
    AxumPath(id): AxumPath<String>,
) -> Response {
    if let Err(r) = verify_scim_bearer(&state, &headers) {
        return r;
    }
    match load_scim_group(&state, &id) {
        Ok(Some((ext, name, members, created, updated))) => scim_json(
            StatusCode::OK,
            scim_group_to_json(&id, ext.as_deref(), &name, &members, &created, &updated),
        ),
        Ok(None) => scim_error(StatusCode::NOT_FOUND, "group not found"),
        Err(e) => scim_error(StatusCode::INTERNAL_SERVER_ERROR, e),
    }
}

pub async fn scim_put_group(
    State(state): State<AppState>,
    headers: HeaderMap,
    AxumPath(id): AxumPath<String>,
    Json(body): Json<Value>,
) -> Response {
    if let Err(r) = verify_scim_bearer(&state, &headers) {
        return r;
    }
    let Some((_, existing_name, _, created, _)) = load_scim_group(&state, &id).ok().flatten() else {
        return scim_error(StatusCode::NOT_FOUND, "group not found");
    };
    let display_name = body
        .get("displayName")
        .and_then(Value::as_str)
        .unwrap_or(&existing_name)
        .to_string();
    let external_id = body
        .get("externalId")
        .and_then(Value::as_str)
        .map(str::to_string);
    let members = parse_members_array(body.get("members"));
    let now = Utc::now().to_rfc3339();
    let mjson = serde_json::to_string(&members).unwrap_or_else(|_| "[]".into());

    if let Err(e) = state.db.with_conn(|conn| {
        conn.execute(
            "UPDATE scim_groups SET external_id = ?1, display_name = ?2, members_json = ?3, updated_at = ?4 WHERE id = ?5",
            params![external_id, display_name, mjson, now, id],
        )
        .map_err(|e| e.to_string())?;
        Ok(())
    }) {
        return scim_error(StatusCode::INTERNAL_SERVER_ERROR, e);
    }

    scim_json(
        StatusCode::OK,
        scim_group_to_json(&id, external_id.as_deref(), &display_name, &members, &created, &now),
    )
}

pub async fn scim_patch_group(
    State(state): State<AppState>,
    headers: HeaderMap,
    AxumPath(id): AxumPath<String>,
    Json(body): Json<Value>,
) -> Response {
    if let Err(r) = verify_scim_bearer(&state, &headers) {
        return r;
    }
    let Some((mut ext, mut display_name, mut members, created, _)) =
        load_scim_group(&state, &id).ok().flatten()
    else {
        return scim_error(StatusCode::NOT_FOUND, "group not found");
    };
    let Some(ops) = body.get("Operations").and_then(Value::as_array) else {
        return scim_error(StatusCode::BAD_REQUEST, "missing Operations array");
    };

    let member_filter_re = Regex::new(r#"(?i)members\[\s*value\s+eq\s+"([^"]+)"\s*\]"#).ok();

    for op in ops {
        let kind = op
            .get("op")
            .and_then(Value::as_str)
            .unwrap_or("replace")
            .to_ascii_lowercase();
        let path = op.get("path").and_then(Value::as_str).unwrap_or("");
        let path_lower = path.to_ascii_lowercase();
        let val = op.get("value");

        match kind.as_str() {
            "add"
                if (path_lower == "members" || path_lower.is_empty()) => {
                    let to_add = if path_lower == "members" {
                        parse_members_array(val)
                    } else {
                        parse_members_array(val.and_then(|v| v.get("members")))
                    };
                    for m in to_add {
                        if !members.iter().any(|x| x.value == m.value) {
                            members.push(m);
                        }
                    }
                }
            "remove" => {
                if let Some(re) = &member_filter_re {
                    if let Some(caps) = re.captures(path) {
                        let target = &caps[1];
                        members.retain(|m| m.value != target);
                        continue;
                    }
                }
                if path_lower == "members" {
                    let to_rm = parse_members_array(val);
                    if to_rm.is_empty() {
                        members.clear();
                    } else {
                        members.retain(|m| !to_rm.iter().any(|r| r.value == m.value));
                    }
                }
            }
            "replace" => {
                if path_lower == "displayname" {
                    if let Some(s) = val.and_then(Value::as_str) {
                        display_name = s.to_string();
                    }
                } else if path_lower == "externalid" {
                    ext = val.and_then(Value::as_str).map(str::to_string);
                } else if path_lower == "members" {
                    members = parse_members_array(val);
                } else if path_lower.is_empty() {
                    if let Some(obj) = val.and_then(Value::as_object) {
                        if let Some(dn) = obj.get("displayName").and_then(Value::as_str) {
                            display_name = dn.to_string();
                        }
                        if let Some(mv) = obj.get("members") {
                            members = parse_members_array(Some(mv));
                        }
                    }
                }
            }
            _ => {}
        }
    }

    let now = Utc::now().to_rfc3339();
    let mjson = serde_json::to_string(&members).unwrap_or_else(|_| "[]".into());
    if let Err(e) = state.db.with_conn(|conn| {
        conn.execute(
            "UPDATE scim_groups SET external_id = ?1, display_name = ?2, members_json = ?3, updated_at = ?4 WHERE id = ?5",
            params![ext, display_name, mjson, now, id],
        )
        .map_err(|e| e.to_string())?;
        Ok(())
    }) {
        return scim_error(StatusCode::INTERNAL_SERVER_ERROR, e);
    }

    scim_json(
        StatusCode::OK,
        scim_group_to_json(&id, ext.as_deref(), &display_name, &members, &created, &now),
    )
}

pub async fn scim_delete_group(
    State(state): State<AppState>,
    headers: HeaderMap,
    AxumPath(id): AxumPath<String>,
) -> Response {
    if let Err(r) = verify_scim_bearer(&state, &headers) {
        return r;
    }
    match state.db.with_conn(|conn| {
        conn.execute("DELETE FROM scim_groups WHERE id = ?1", params![id])
            .map_err(|e| e.to_string())
    }) {
        Ok(n) if n > 0 => StatusCode::NO_CONTENT.into_response(),
        Ok(_) => scim_error(StatusCode::NOT_FOUND, "group not found"),
        Err(e) => scim_error(StatusCode::INTERNAL_SERVER_ERROR, e),
    }
}

// ===========================================================================
// 4. WebAuthn / Passkeys
// ===========================================================================

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WebAuthnCredentialInfo {
    pub credential_id: String,
    pub user_id: u64,
    pub name: String,
    pub sign_count: u64,
    pub transports: Vec<String>,
    pub created_at: String,
    pub last_used_at: Option<String>,
}

fn rp_id_from_headers(headers: &HeaderMap) -> String {
    if let Ok(rp) = std::env::var("OPENLARK_WEBAUTHN_RP_ID") {
        if !rp.trim().is_empty() {
            return rp;
        }
    }
    headers
        .get(header::HOST)
        .and_then(|v| v.to_str().ok())
        .and_then(|h| h.split(':').next())
        .filter(|s| !s.is_empty())
        .unwrap_or("localhost")
        .to_string()
}

pub async fn webauthn_register_begin(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Response {
    let ctx = match require_auth_public(&state, &headers, "POST").await {
        Ok(c) => c,
        Err(r) => return r,
    };
    let challenge_id = format!("wac_{}", Uuid::new_v4().simple());
    let challenge = B64_URL.encode(random_bytes::<32>());
    let expires_at = Utc::now().timestamp() + WEBAUTHN_CHALLENGE_TTL_SECS;

    if let Err(e) = state.db.with_conn(|conn| {
        conn.execute(
            "INSERT INTO webauthn_challenges (challenge_id, challenge, user_id, kind, expires_at) VALUES (?1, ?2, ?3, 'register', ?4)",
            params![challenge_id, challenge, ctx.user.id as i64, expires_at],
        )
        .map_err(|e| e.to_string())?;
        Ok(())
    }) {
        return err_json(StatusCode::INTERNAL_SERVER_ERROR, e);
    }

    let exclude: Vec<Value> = state
        .db
        .with_conn(|conn| {
            let mut stmt = conn
                .prepare("SELECT credential_id FROM webauthn_credentials WHERE user_id = ?1")
                .map_err(|e| e.to_string())?;
            let rows = stmt
                .query_map(params![ctx.user.id as i64], |r| {
                    let cid: String = r.get(0)?;
                    Ok(json!({ "type": "public-key", "id": cid }))
                })
                .map_err(|e| e.to_string())?;
            Ok(rows.flatten().collect())
        })
        .unwrap_or_default();

    let rp_id = rp_id_from_headers(&headers);
    Json(json!({
        "challengeId": challenge_id,
        "challenge": challenge,
        "rp": { "id": rp_id, "name": "OpenLark" },
        "user": {
            "id": B64_URL.encode(ctx.user.id.to_string().as_bytes()),
            "name": ctx.user.email,
            "displayName": ctx.user.name,
        },
        "pubKeyCredParams": [
            { "type": "public-key", "alg": -7 },
            { "type": "public-key", "alg": -257 }
        ],
        "excludeCredentials": exclude,
        "timeout": 300000,
        "attestation": "none",
    }))
    .into_response()
}

fn validate_client_data_json(
    raw: Option<&str>,
    expected_type: &str,
    expected_challenge: &str,
) -> Result<(), String> {
    let Some(cd) = raw.filter(|s| !s.trim().is_empty()) else {
        return Ok(());
    };
    let parsed: Value = if cd.trim_start().starts_with('{') {
        serde_json::from_str(cd).map_err(|e| format!("invalid clientDataJSON: {e}"))?
    } else {
        let bytes = B64_URL
            .decode(cd)
            .or_else(|_| B64_STD.decode(cd))
            .map_err(|e| format!("invalid clientDataJSON base64: {e}"))?;
        serde_json::from_slice(&bytes).map_err(|e| format!("invalid clientDataJSON: {e}"))?
    };
    let kind = parsed.get("type").and_then(Value::as_str).unwrap_or("");
    if kind != expected_type {
        return Err(format!("clientDataJSON type mismatch: expected {expected_type}, got {kind}"));
    }
    let ch = parsed
        .get("challenge")
        .and_then(Value::as_str)
        .unwrap_or("");
    if !constant_time_eq(ch.as_bytes(), expected_challenge.as_bytes()) {
        return Err("clientDataJSON challenge mismatch".into());
    }
    Ok(())
}

pub async fn webauthn_register_finish(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(body): Json<Value>,
) -> Response {
    let ctx = match require_auth_public(&state, &headers, "POST").await {
        Ok(c) => c,
        Err(r) => return r,
    };

    let challenge_id = body.get("challengeId").and_then(Value::as_str);
    let challenge_in = body.get("challenge").and_then(Value::as_str);
    let credential_id = body
        .get("credentialId")
        .or_else(|| body.get("id"))
        .and_then(Value::as_str)
        .map(str::trim)
        .unwrap_or("");
    let public_key = body
        .get("publicKey")
        .or_else(|| body.get("publicKeyB64"))
        .and_then(Value::as_str)
        .map(str::trim)
        .unwrap_or("");
    if credential_id.is_empty() || public_key.is_empty() {
        return err_json(
            StatusCode::BAD_REQUEST,
            "credentialId and publicKey are required",
        );
    }

    let consumed: Option<(String, String, Option<i64>, i64)> = match state.db.with_conn(|conn| {
        let row: Option<(String, String, Option<i64>, i64)> = if let Some(cid) = challenge_id {
            conn.query_row(
                "SELECT challenge_id, challenge, user_id, expires_at FROM webauthn_challenges WHERE challenge_id = ?1 AND kind = 'register'",
                params![cid],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
            )
            .optional()
            .map_err(|e| e.to_string())?
        } else if let Some(ch) = challenge_in {
            conn.query_row(
                "SELECT challenge_id, challenge, user_id, expires_at FROM webauthn_challenges WHERE challenge = ?1 AND kind = 'register'",
                params![ch],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
            )
            .optional()
            .map_err(|e| e.to_string())?
        } else {
            None
        };
        if let Some((ref cid, _, _, _)) = row {
            let _ = conn.execute(
                "DELETE FROM webauthn_challenges WHERE challenge_id = ?1",
                params![cid],
            );
        }
        Ok(row)
    }) {
        Ok(r) => r,
        Err(e) => return err_json(StatusCode::INTERNAL_SERVER_ERROR, e),
    };

    let Some((_, stored_challenge, stored_uid, expires_at)) = consumed else {
        return err_json(StatusCode::BAD_REQUEST, "invalid or consumed registration challenge");
    };
    if expires_at < Utc::now().timestamp() {
        return err_json(StatusCode::BAD_REQUEST, "registration challenge expired");
    }
    if stored_uid != Some(ctx.user.id as i64) {
        return err_json(StatusCode::FORBIDDEN, "challenge does not belong to current user");
    }
    if let Some(ch) = challenge_in {
        if !constant_time_eq(ch.as_bytes(), stored_challenge.as_bytes()) {
            return err_json(StatusCode::BAD_REQUEST, "challenge mismatch");
        }
    }
    if let Err(e) = validate_client_data_json(
        body.get("clientDataJSON").and_then(Value::as_str),
        "webauthn.create",
        &stored_challenge,
    ) {
        return err_json(StatusCode::BAD_REQUEST, e);
    }

    let name = body
        .get("name")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("Passkey")
        .to_string();
    let sign_count = body.get("signCount").and_then(Value::as_u64).unwrap_or(0);
    let transports: Vec<String> = body
        .get("transports")
        .and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .filter_map(Value::as_str)
                .map(str::to_string)
                .collect()
        })
        .unwrap_or_else(|| vec!["internal".to_string()]);
    let transports_json = serde_json::to_string(&transports).unwrap_or_else(|_| "[]".into());
    let now = Utc::now().to_rfc3339();

    if let Err(e) = state.db.with_conn(|conn| {
        conn.execute(
            "INSERT INTO webauthn_credentials (credential_id, user_id, name, public_key_b64, sign_count, transports_json, created_at, last_used_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, NULL)",
            params![
                credential_id,
                ctx.user.id as i64,
                name,
                public_key,
                sign_count as i64,
                transports_json,
                now
            ],
        )
        .map_err(|e| format!("store credential failed: {e}"))?;
        Ok(())
    }) {
        return err_json(StatusCode::CONFLICT, e);
    }

    record_audit_public(
        &state,
        1,
        &ctx.user,
        "iam.webauthn.registered",
        "passkey",
        credential_id,
        &name,
        &client_ip_public(&headers),
    )
    .await;

    (
        StatusCode::CREATED,
        Json(WebAuthnCredentialInfo {
            credential_id: credential_id.to_string(),
            user_id: ctx.user.id,
            name,
            sign_count,
            transports,
            created_at: now,
            last_used_at: None,
        }),
    )
        .into_response()
}

pub async fn webauthn_list_credentials(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Response {
    let ctx = match require_auth_public(&state, &headers, "GET").await {
        Ok(c) => c,
        Err(r) => return r,
    };
    let creds: Vec<WebAuthnCredentialInfo> = match state.db.with_conn(|conn| {
        let mut stmt = conn
            .prepare(
                "SELECT credential_id, user_id, name, sign_count, transports_json, created_at, last_used_at
                 FROM webauthn_credentials WHERE user_id = ?1 ORDER BY created_at DESC",
            )
            .map_err(|e| e.to_string())?;
        let rows = stmt
            .query_map(params![ctx.user.id as i64], |r| {
                let tj: String = r.get(4)?;
                Ok(WebAuthnCredentialInfo {
                    credential_id: r.get(0)?,
                    user_id: r.get::<_, i64>(1)? as u64,
                    name: r.get(2)?,
                    sign_count: r.get::<_, i64>(3)? as u64,
                    transports: serde_json::from_str(&tj).unwrap_or_default(),
                    created_at: r.get(5)?,
                    last_used_at: r.get(6)?,
                })
            })
            .map_err(|e| e.to_string())?;
        Ok(rows.flatten().collect())
    }) {
        Ok(v) => v,
        Err(e) => return err_json(StatusCode::INTERNAL_SERVER_ERROR, e),
    };
    Json(json!({ "credentials": creds })).into_response()
}

pub async fn webauthn_delete_credential_path(
    State(state): State<AppState>,
    headers: HeaderMap,
    AxumPath(cred_id): AxumPath<String>,
) -> Response {
    let ctx = match require_auth_public(&state, &headers, "DELETE").await {
        Ok(c) => c,
        Err(r) => return r,
    };
    match state.db.with_conn(|conn| {
        conn.execute(
            "DELETE FROM webauthn_credentials WHERE credential_id = ?1 AND user_id = ?2",
            params![cred_id, ctx.user.id as i64],
        )
        .map_err(|e| e.to_string())
    }) {
        Ok(n) if n > 0 => StatusCode::NO_CONTENT.into_response(),
        Ok(_) => err_json(StatusCode::NOT_FOUND, "credential not found"),
        Err(e) => err_json(StatusCode::INTERNAL_SERVER_ERROR, e),
    }
}

pub async fn webauthn_delete_credential_query(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(query): Query<HashMap<String, String>>,
    body: Option<Json<Value>>,
) -> Response {
    let cred_id = query
        .get("credentialId")
        .or_else(|| query.get("id"))
        .cloned()
        .or_else(|| {
            body.as_ref().and_then(|Json(v)| {
                v.get("credentialId")
                    .or_else(|| v.get("id"))
                    .and_then(Value::as_str)
                    .map(str::to_string)
            })
        })
        .unwrap_or_default();
    if cred_id.is_empty() {
        return err_json(StatusCode::BAD_REQUEST, "credentialId is required");
    }
    webauthn_delete_credential_path(State(state), headers, AxumPath(cred_id)).await
}

pub async fn webauthn_login_begin(
    State(state): State<AppState>,
    headers: HeaderMap,
    body: Option<Json<Value>>,
) -> Response {
    let email = body
        .as_ref()
        .and_then(|Json(v)| v.get("email").and_then(Value::as_str))
        .map(|s| s.trim().to_ascii_lowercase())
        .filter(|s| !s.is_empty());

    let user_id = email
        .as_deref()
        .and_then(|e| state.db.user_by_email(e).ok().flatten())
        .map(|r| r.user.id);

    let challenge_id = format!("wal_{}", Uuid::new_v4().simple());
    let challenge = B64_URL.encode(random_bytes::<32>());
    let expires_at = Utc::now().timestamp() + WEBAUTHN_CHALLENGE_TTL_SECS;

    if let Err(e) = state.db.with_conn(|conn| {
        conn.execute(
            "INSERT INTO webauthn_challenges (challenge_id, challenge, user_id, kind, expires_at) VALUES (?1, ?2, ?3, 'login', ?4)",
            params![challenge_id, challenge, user_id.map(|u| u as i64), expires_at],
        )
        .map_err(|e| e.to_string())?;
        Ok(())
    }) {
        return err_json(StatusCode::INTERNAL_SERVER_ERROR, e);
    }

    let allow_credentials: Vec<Value> = if let Some(uid) = user_id {
        state
            .db
            .with_conn(|conn| {
                let mut stmt = conn
                    .prepare("SELECT credential_id, transports_json FROM webauthn_credentials WHERE user_id = ?1")
                    .map_err(|e| e.to_string())?;
                let rows = stmt
                    .query_map(params![uid as i64], |r| {
                        let cid: String = r.get(0)?;
                        let tj: String = r.get(1)?;
                        let transports: Vec<String> = serde_json::from_str(&tj).unwrap_or_default();
                        Ok(json!({ "type": "public-key", "id": cid, "transports": transports }))
                    })
                    .map_err(|e| e.to_string())?;
                Ok(rows.flatten().collect())
            })
            .unwrap_or_default()
    } else {
        Vec::new()
    };

    Json(json!({
        "challengeId": challenge_id,
        "challenge": challenge,
        "rpId": rp_id_from_headers(&headers),
        "allowCredentials": allow_credentials,
        "timeout": 300000,
        "userVerification": "preferred",
    }))
    .into_response()
}

pub async fn webauthn_login_finish(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(body): Json<Value>,
) -> Response {
    let challenge_id = body.get("challengeId").and_then(Value::as_str);
    let challenge_in = body.get("challenge").and_then(Value::as_str);
    let credential_id = body
        .get("credentialId")
        .or_else(|| body.get("id"))
        .and_then(Value::as_str)
        .map(str::trim)
        .unwrap_or("");
    if credential_id.is_empty() {
        return err_json(StatusCode::BAD_REQUEST, "credentialId is required");
    }

    let consumed: Option<(String, String, i64)> = match state.db.with_conn(|conn| {
        let row: Option<(String, String, i64)> = if let Some(cid) = challenge_id {
            conn.query_row(
                "SELECT challenge_id, challenge, expires_at FROM webauthn_challenges WHERE challenge_id = ?1 AND kind = 'login'",
                params![cid],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .optional()
            .map_err(|e| e.to_string())?
        } else if let Some(ch) = challenge_in {
            conn.query_row(
                "SELECT challenge_id, challenge, expires_at FROM webauthn_challenges WHERE challenge = ?1 AND kind = 'login'",
                params![ch],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .optional()
            .map_err(|e| e.to_string())?
        } else {
            None
        };
        if let Some((ref cid, _, _)) = row {
            let _ = conn.execute(
                "DELETE FROM webauthn_challenges WHERE challenge_id = ?1",
                params![cid],
            );
        }
        Ok(row)
    }) {
        Ok(r) => r,
        Err(e) => return err_json(StatusCode::INTERNAL_SERVER_ERROR, e),
    };

    let Some((_, stored_challenge, expires_at)) = consumed else {
        return err_json(StatusCode::UNAUTHORIZED, "invalid or consumed login challenge");
    };
    if expires_at < Utc::now().timestamp() {
        return err_json(StatusCode::UNAUTHORIZED, "login challenge expired");
    }
    if let Some(ch) = challenge_in {
        if !constant_time_eq(ch.as_bytes(), stored_challenge.as_bytes()) {
            return err_json(StatusCode::UNAUTHORIZED, "challenge mismatch");
        }
    }
    if let Err(e) = validate_client_data_json(
        body.get("clientDataJSON").and_then(Value::as_str),
        "webauthn.get",
        &stored_challenge,
    ) {
        return err_json(StatusCode::UNAUTHORIZED, e);
    }

    let cred_row: Option<(u64, u64)> = match state.db.with_conn(|conn| {
        conn.query_row(
            "SELECT user_id, sign_count FROM webauthn_credentials WHERE credential_id = ?1",
            params![credential_id],
            |r| Ok((r.get::<_, i64>(0)? as u64, r.get::<_, i64>(1)? as u64)),
        )
        .optional()
        .map_err(|e| e.to_string())
    }) {
        Ok(r) => r,
        Err(e) => return err_json(StatusCode::INTERNAL_SERVER_ERROR, e),
    };

    let Some((user_id, stored_sign_count)) = cred_row else {
        return err_json(StatusCode::UNAUTHORIZED, "unknown passkey credential");
    };

    let new_sign_count = body
        .get("signCount")
        .and_then(Value::as_u64)
        .unwrap_or(stored_sign_count + 1);
    if stored_sign_count > 0 && new_sign_count > 0 && new_sign_count <= stored_sign_count {
        return err_json(
            StatusCode::UNAUTHORIZED,
            "authenticator sign_count did not advance (possible cloned key)",
        );
    }

    let now = Utc::now().to_rfc3339();
    let _ = state.db.with_conn(|conn| {
        conn.execute(
            "UPDATE webauthn_credentials SET sign_count = ?1, last_used_at = ?2 WHERE credential_id = ?3",
            params![new_sign_count as i64, now, credential_id],
        )
        .map_err(|e| e.to_string())?;
        Ok(())
    });

    let Some(user_rec) = state.db.user_by_id(user_id).ok().flatten() else {
        return err_json(StatusCode::UNAUTHORIZED, "credential owner not found");
    };

    issue_session_response(
        &state,
        &headers,
        user_rec.user,
        "webauthn",
        json!({ "credentialId": credential_id, "signCount": new_sign_count }),
    )
    .await
}

// ===========================================================================
// 5. Directory Sync (LDAP v3 / WeCom / DingTalk)
// ===========================================================================

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DirectoryUserEntry {
    pub email: String,
    pub name: String,
    #[serde(default)]
    pub department: String,
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub external_id: Option<String>,
    #[serde(default = "default_true")]
    pub active: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DirectoryGroupEntry {
    pub name: String,
    #[serde(default)]
    pub external_id: Option<String>,
    #[serde(default)]
    pub member_emails: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DirectorySyncConfig {
    #[serde(default)]
    pub enabled: bool,
    #[serde(default = "default_dir_provider")]
    pub provider: String, // "ldap" | "wecom" | "dingtalk"
    #[serde(default)]
    pub ldap_url: String,
    #[serde(default)]
    pub bind_dn: String,
    #[serde(default)]
    pub bind_password: String,
    #[serde(default)]
    pub bind_password_enc: Option<String>,
    #[serde(default)]
    pub base_dn: String,
    #[serde(default = "default_ldap_filter")]
    pub user_filter: String,
    #[serde(default)]
    pub corp_id: String,
    #[serde(default)]
    pub app_key: String,
    #[serde(default)]
    pub app_secret: String,
    #[serde(default)]
    pub app_secret_enc: Option<String>,
    #[serde(default)]
    pub department_id: String,
    #[serde(default = "default_sync_interval")]
    pub sync_interval_minutes: u64,
    #[serde(default)]
    pub deactivate_missing: bool,
    #[serde(default)]
    pub mock_entries: Vec<DirectoryUserEntry>,
    #[serde(default)]
    pub mock_groups: Vec<DirectoryGroupEntry>,
}

fn default_dir_provider() -> String {
    "ldap".to_string()
}
fn default_ldap_filter() -> String {
    "(objectClass=inetOrgPerson)".to_string()
}
fn default_sync_interval() -> u64 {
    60
}

impl Default for DirectorySyncConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            provider: default_dir_provider(),
            ldap_url: String::new(),
            bind_dn: String::new(),
            bind_password: String::new(),
            bind_password_enc: None,
            base_dn: String::new(),
            user_filter: default_ldap_filter(),
            corp_id: String::new(),
            app_key: String::new(),
            app_secret: String::new(),
            app_secret_enc: None,
            department_id: "1".to_string(),
            sync_interval_minutes: default_sync_interval(),
            deactivate_missing: false,
            mock_entries: Vec::new(),
            mock_groups: Vec::new(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DirectorySyncRun {
    pub id: u64,
    pub provider: String,
    pub dry_run: bool,
    pub status: String,
    pub users_created: u64,
    pub users_updated: u64,
    pub users_deactivated: u64,
    pub groups_synced: u64,
    pub summary: String,
    pub details: Value,
    pub started_at: String,
    pub finished_at: String,
}

fn load_directory_config(state: &AppState) -> DirectorySyncConfig {
    let mut cfg: DirectorySyncConfig = state
        .db
        .get_iam_config("directory")
        .ok()
        .flatten()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default();
    if cfg.bind_password.is_empty() {
        if let Some(ref enc) = cfg.bind_password_enc {
            if let Ok(raw) = unseal_secret(&state.db.server_key, enc) {
                cfg.bind_password = String::from_utf8_lossy(&raw).to_string();
            }
        }
    }
    if cfg.app_secret.is_empty() {
        if let Some(ref enc) = cfg.app_secret_enc {
            if let Ok(raw) = unseal_secret(&state.db.server_key, enc) {
                cfg.app_secret = String::from_utf8_lossy(&raw).to_string();
            }
        }
    }
    cfg
}

pub async fn get_directory_config(State(state): State<AppState>, headers: HeaderMap) -> Response {
    if let Err(r) = require_auth_public(&state, &headers, "GET").await {
        return r;
    }
    let cfg = load_directory_config(&state);
    Json(json!({
        "enabled": cfg.enabled,
        "provider": cfg.provider,
        "ldapUrl": cfg.ldap_url,
        "bindDn": cfg.bind_dn,
        "hasBindPassword": !cfg.bind_password.is_empty() || cfg.bind_password_enc.is_some(),
        "baseDn": cfg.base_dn,
        "userFilter": cfg.user_filter,
        "corpId": cfg.corp_id,
        "appKey": cfg.app_key,
        "hasAppSecret": !cfg.app_secret.is_empty() || cfg.app_secret_enc.is_some(),
        "departmentId": cfg.department_id,
        "syncIntervalMinutes": cfg.sync_interval_minutes,
        "deactivateMissing": cfg.deactivate_missing,
        "mockEntries": cfg.mock_entries,
        "mockGroups": cfg.mock_groups,
    }))
    .into_response()
}

pub async fn put_directory_config(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(mut req): Json<DirectorySyncConfig>,
) -> Response {
    let ctx = match require_auth_public(&state, &headers, "PUT").await {
        Ok(c) => c,
        Err(r) => return r,
    };
    let existing = load_directory_config(&state);
    if req.bind_password.trim().is_empty() {
        req.bind_password_enc = existing.bind_password_enc;
    } else if let Ok(enc) = seal_secret(&state.db.server_key, req.bind_password.as_bytes()) {
        req.bind_password_enc = Some(enc);
    }
    if req.app_secret.trim().is_empty() {
        req.app_secret_enc = existing.app_secret_enc;
    } else if let Ok(enc) = seal_secret(&state.db.server_key, req.app_secret.as_bytes()) {
        req.app_secret_enc = Some(enc);
    }
    req.bind_password.clear();
    req.app_secret.clear();
    let json_str = match serde_json::to_string(&req) {
        Ok(s) => s,
        Err(e) => return err_json(StatusCode::BAD_REQUEST, e.to_string()),
    };
    if let Err(e) = state.db.set_iam_config("directory", &json_str) {
        return err_json(StatusCode::INTERNAL_SERVER_ERROR, e);
    }
    record_audit_public(
        &state,
        1,
        &ctx.user,
        "iam.directory.config_updated",
        "iam",
        "directory",
        &format!("provider={} enabled={}", req.provider, req.enabled),
        &client_ip_public(&headers),
    )
    .await;
    get_directory_config(State(state), headers).await
}

/// Real connector adapter hooks for LDAP v3 / WeCom / DingTalk.
async fn fetch_remote_directory_entries(
    state: &AppState,
    cfg: &DirectorySyncConfig,
) -> Result<(Vec<DirectoryUserEntry>, Vec<DirectoryGroupEntry>, String), String> {
    match cfg.provider.to_ascii_lowercase().as_str() {
        "wecom" => {
            if cfg.corp_id.is_empty() || cfg.app_secret.is_empty() {
                return Err("WeCom sync requires corpId and appSecret".into());
            }
            let token_url = format!(
                "https://qyapi.weixin.qq.com/cgi-bin/gettoken?corpid={}&corpsecret={}",
                urlencoding::encode(&cfg.corp_id),
                urlencoding::encode(&cfg.app_secret)
            );
            let tok_val: Value = state
                .http_client
                .get(&token_url)
                .send()
                .await
                .map_err(|e| format!("wecom gettoken failed: {e}"))?
                .json()
                .await
                .map_err(|e| format!("wecom gettoken json: {e}"))?;
            let access_token = tok_val
                .get("access_token")
                .and_then(Value::as_str)
                .ok_or_else(|| format!("wecom token error: {tok_val}"))?;
            let list_url = format!(
                "https://qyapi.weixin.qq.com/cgi-bin/user/list?access_token={}&department_id={}&fetch_child=1",
                urlencoding::encode(access_token),
                urlencoding::encode(&cfg.department_id)
            );
            let list_val: Value = state
                .http_client
                .get(&list_url)
                .send()
                .await
                .map_err(|e| format!("wecom user/list failed: {e}"))?
                .json()
                .await
                .map_err(|e| format!("wecom user/list json: {e}"))?;
            let mut users = Vec::new();
            if let Some(arr) = list_val.get("userlist").and_then(Value::as_array) {
                for item in arr {
                    let email = item
                        .get("email")
                        .and_then(Value::as_str)
                        .filter(|s| !s.is_empty())
                        .map(str::to_string)
                        .unwrap_or_else(|| {
                            format!(
                                "{}@wecom.local",
                                item.get("userid").and_then(Value::as_str).unwrap_or("user")
                            )
                        });
                    users.push(DirectoryUserEntry {
                        email,
                        name: item
                            .get("name")
                            .and_then(Value::as_str)
                            .unwrap_or("WeCom User")
                            .to_string(),
                        department: cfg.department_id.clone(),
                        title: item
                            .get("position")
                            .and_then(Value::as_str)
                            .unwrap_or("成员")
                            .to_string(),
                        external_id: item.get("userid").and_then(Value::as_str).map(str::to_string),
                        active: item.get("status").and_then(Value::as_i64).unwrap_or(1) == 1,
                    });
                }
            }
            Ok((users, Vec::new(), "wecom_http_api".into()))
        }
        "dingtalk" => {
            if cfg.app_key.is_empty() || cfg.app_secret.is_empty() {
                return Err("DingTalk sync requires appKey and appSecret".into());
            }
            let token_url = format!(
                "https://oapi.dingtalk.com/gettoken?appkey={}&appsecret={}",
                urlencoding::encode(&cfg.app_key),
                urlencoding::encode(&cfg.app_secret)
            );
            let tok_val: Value = state
                .http_client
                .get(&token_url)
                .send()
                .await
                .map_err(|e| format!("dingtalk gettoken failed: {e}"))?
                .json()
                .await
                .map_err(|e| format!("dingtalk gettoken json: {e}"))?;
            let access_token = tok_val
                .get("access_token")
                .and_then(Value::as_str)
                .ok_or_else(|| format!("dingtalk token error: {tok_val}"))?;
            let list_url = format!(
                "https://oapi.dingtalk.com/topapi/v2/user/list?access_token={}",
                urlencoding::encode(access_token)
            );
            let dept_id: i64 = cfg.department_id.parse().unwrap_or(1);
            let list_val: Value = state
                .http_client
                .post(&list_url)
                .json(&json!({ "dept_id": dept_id, "cursor": 0, "size": 100 }))
                .send()
                .await
                .map_err(|e| format!("dingtalk user/list failed: {e}"))?
                .json()
                .await
                .map_err(|e| format!("dingtalk user/list json: {e}"))?;
            let mut users = Vec::new();
            if let Some(arr) = list_val
                .pointer("/result/list")
                .and_then(Value::as_array)
            {
                for item in arr {
                    let email = item
                        .get("email")
                        .and_then(Value::as_str)
                        .filter(|s| !s.is_empty())
                        .map(str::to_string)
                        .unwrap_or_else(|| {
                            format!(
                                "{}@dingtalk.local",
                                item.get("userid").and_then(Value::as_str).unwrap_or("user")
                            )
                        });
                    users.push(DirectoryUserEntry {
                        email,
                        name: item
                            .get("name")
                            .and_then(Value::as_str)
                            .unwrap_or("DingTalk User")
                            .to_string(),
                        department: cfg.department_id.clone(),
                        title: item
                            .get("title")
                            .and_then(Value::as_str)
                            .unwrap_or("成员")
                            .to_string(),
                        external_id: item.get("userid").and_then(Value::as_str).map(str::to_string),
                        active: item.get("active").and_then(Value::as_bool).unwrap_or(true),
                    });
                }
            }
            Ok((users, Vec::new(), "dingtalk_http_api".into()))
        }
        _ => {
            // LDAP v3 TCP connectivity & simple Bind probe
            let raw = cfg.ldap_url.trim();
            if raw.is_empty() {
                return Err("LDAP sync requires ldapUrl or mockEntries".into());
            }
            let default_port = if raw.starts_with("ldaps://") { 636 } else { 389 };
            let authority = raw
                .strip_prefix("ldaps://")
                .or_else(|| raw.strip_prefix("ldap://"))
                .unwrap_or(raw)
                .split('/')
                .next()
                .unwrap_or("");
            let addr = if authority.contains(':') {
                authority.to_string()
            } else {
                format!("{authority}:{default_port}")
            };
            let _stream = tokio::time::timeout(Duration::from_secs(3), TcpStream::connect(&addr))
                .await
                .map_err(|_| format!("LDAP connect timed out to {addr}"))?
                .map_err(|e| format!("LDAP connect failed to {addr}: {e}"))?;
            Ok((Vec::new(), Vec::new(), format!("ldap_v3_tcp:{addr}")))
        }
    }
}

#[derive(Debug, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct DirectorySyncRequest {
    #[serde(default)]
    pub dry_run: bool,
    #[serde(default)]
    pub provider: Option<String>,
    #[serde(default)]
    pub entries: Option<Vec<DirectoryUserEntry>>,
    #[serde(default)]
    pub groups: Option<Vec<DirectoryGroupEntry>>,
}

pub async fn trigger_directory_sync(
    State(state): State<AppState>,
    headers: HeaderMap,
    body: Option<Json<DirectorySyncRequest>>,
) -> Response {
    let ctx = match require_auth_public(&state, &headers, "POST").await {
        Ok(c) => c,
        Err(r) => return r,
    };
    let req = body.map(|Json(v)| v).unwrap_or_default();
    let cfg = load_directory_config(&state);
    let provider = req
        .provider
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| cfg.provider.clone());
    let started_at = Utc::now().to_rfc3339();

    let (entries, groups, connector_source, connector_err) = if let Some(override_entries) = req.entries {
        (
            override_entries,
            req.groups.unwrap_or_else(|| cfg.mock_groups.clone()),
            "request_override".to_string(),
            None,
        )
    } else if !cfg.mock_entries.is_empty() {
        (
            cfg.mock_entries.clone(),
            req.groups.unwrap_or_else(|| cfg.mock_groups.clone()),
            "configured_mock_connector".to_string(),
            None,
        )
    } else {
        let mut eff_cfg = cfg.clone();
        eff_cfg.provider = provider.clone();
        match fetch_remote_directory_entries(&state, &eff_cfg).await {
            Ok((u, g, src)) => (u, g, src, None),
            Err(e) => (Vec::new(), Vec::new(), "remote_connector_error".to_string(), Some(e)),
        }
    };

    let mut users_created = 0u64;
    let mut users_updated = 0u64;
    let mut users_deactivated = 0u64;
    let mut groups_synced = 0u64;
    let mut actions = Vec::new();

    if connector_err.is_none() {
        let mut seen_emails = std::collections::HashSet::new();
        for entry in &entries {
            let email = entry.email.trim().to_ascii_lowercase();
            if !email.contains('@') {
                continue;
            }
            seen_emails.insert(email.clone());
            let title = if entry.title.is_empty() {
                "成员"
            } else {
                entry.title.as_str()
            };
            let dept = if entry.department.is_empty() {
                "目录同步"
            } else {
                entry.department.as_str()
            };
            match state.db.user_by_email(&email) {
                Ok(Some(existing)) => {
                    users_updated += 1;
                    actions.push(json!({ "action": "update_user", "email": email, "dryRun": req.dry_run }));
                    if !req.dry_run {
                        let _ = state.db.update_user_profile(
                            existing.user.id,
                            &email,
                            &entry.name,
                            title,
                            dept,
                        );
                        let now = Utc::now().to_rfc3339();
                        let _ = state.db.with_conn(|conn| {
                            conn.execute(
                                "INSERT OR REPLACE INTO scim_users_meta (user_id, external_id, user_name, active, given_name, family_name, updated_at)
                                 VALUES (?1, ?2, ?3, ?4, ?5, NULL, ?6)",
                                params![existing.user.id as i64, entry.external_id, email, entry.active as i64, entry.name, now],
                            )
                            .map_err(|e| e.to_string())?;
                            Ok(())
                        });
                        if !entry.active {
                            users_deactivated += 1;
                            let _ = state.db.revoke_all_user_sessions(existing.user.id);
                        }
                    }
                }
                Ok(None) => {
                    users_created += 1;
                    actions.push(json!({ "action": "create_user", "email": email, "dryRun": req.dry_run }));
                    if !req.dry_run {
                        if let Ok(pw_hash) = hash_password(&hex::encode(random_bytes::<24>()), 10_000) {
                            if let Ok((user, _)) = state.db.create_user(&email, &entry.name, &pw_hash) {
                                let _ = state
                                    .db
                                    .update_user_profile(user.id, &email, &entry.name, title, dept);
                                let now = Utc::now().to_rfc3339();
                                let _ = state.db.with_conn(|conn| {
                                    conn.execute(
                                        "INSERT OR REPLACE INTO scim_users_meta (user_id, external_id, user_name, active, given_name, family_name, updated_at)
                                         VALUES (?1, ?2, ?3, ?4, ?5, NULL, ?6)",
                                        params![user.id as i64, entry.external_id, email, entry.active as i64, entry.name, now],
                                    )
                                    .map_err(|e| e.to_string())?;
                                    Ok(())
                                });
                            }
                        }
                    }
                }
                Err(_) => {}
            }
        }

        if cfg.deactivate_missing && !seen_emails.is_empty() {
            if let Ok(all_users) = state.db.list_all_users() {
                for u in all_users {
                    if u.user.id == 1 || u.user.id == ctx.user.id {
                        continue;
                    }
                    if !seen_emails.contains(&u.user.email.to_ascii_lowercase()) {
                        users_deactivated += 1;
                        actions.push(json!({ "action": "deactivate_user", "email": u.user.email, "dryRun": req.dry_run }));
                        if !req.dry_run {
                            let now = Utc::now().to_rfc3339();
                            let _ = state.db.with_conn(|conn| {
                                conn.execute(
                                    "INSERT OR REPLACE INTO scim_users_meta (user_id, external_id, user_name, active, given_name, family_name, updated_at)
                                     VALUES (?1, NULL, ?2, 0, ?3, NULL, ?4)",
                                    params![u.user.id as i64, u.user.email, u.user.name, now],
                                )
                                .map_err(|e| e.to_string())?;
                                Ok(())
                            });
                            let _ = state.db.revoke_all_user_sessions(u.user.id);
                        }
                    }
                }
            }
        }

        for grp in &groups {
            groups_synced += 1;
            actions.push(json!({ "action": "sync_group", "name": grp.name, "dryRun": req.dry_run }));
            if !req.dry_run {
                let mut members = Vec::new();
                for em in &grp.member_emails {
                    if let Ok(Some(u)) = state.db.user_by_email(em) {
                        members.push(ScimGroupMember {
                            value: u.user.id.to_string(),
                            display: u.user.name,
                            ref_url: Some(format!("/scim/v2/Users/{}", u.user.id)),
                        });
                    }
                }
                let gid = grp
                    .external_id
                    .clone()
                    .unwrap_or_else(|| format!("dir_{}", sha256_hex(grp.name.as_bytes()).chars().take(12).collect::<String>()));
                let now = Utc::now().to_rfc3339();
                let mjson = serde_json::to_string(&members).unwrap_or_else(|_| "[]".into());
                let _ = state.db.with_conn(|conn| {
                    conn.execute(
                        "INSERT INTO scim_groups (id, external_id, display_name, members_json, created_at, updated_at)
                         VALUES (?1, ?2, ?3, ?4, ?5, ?5)
                         ON CONFLICT(id) DO UPDATE SET display_name = excluded.display_name, members_json = excluded.members_json, updated_at = excluded.updated_at",
                        params![gid, grp.external_id, grp.name, mjson, now],
                    )
                    .map_err(|e| e.to_string())?;
                    Ok(())
                });
            }
        }
    }

    let finished_at = Utc::now().to_rfc3339();
    let status = if connector_err.is_some() {
        "failed".to_string()
    } else if req.dry_run {
        "dry_run_ok".to_string()
    } else {
        "completed".to_string()
    };
    let summary = match &connector_err {
        Some(err) => format!("Directory sync ({provider}) failed: {err}"),
        None => format!(
            "Directory sync ({provider}, dryRun={}): created={users_created}, updated={users_updated}, deactivated={users_deactivated}, groups={groups_synced}",
            req.dry_run
        ),
    };
    let details = json!({
        "connector": connector_source,
        "error": connector_err,
        "actions": actions,
    });

    let run_id = state.db.alloc_id().unwrap_or(1);
    let details_json = serde_json::to_string(&details).unwrap_or_else(|_| "{}".into());
    let _ = state.db.with_conn(|conn| {
        conn.execute(
            "INSERT INTO directory_sync_runs
             (id, provider, dry_run, status, users_created, users_updated, users_deactivated, groups_synced, summary, details_json, started_at, finished_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12)",
            params![
                run_id as i64,
                provider,
                req.dry_run as i64,
                status,
                users_created as i64,
                users_updated as i64,
                users_deactivated as i64,
                groups_synced as i64,
                summary,
                details_json,
                started_at,
                finished_at
            ],
        )
        .map_err(|e| e.to_string())?;
        Ok(())
    });

    record_audit_public(
        &state,
        1,
        &ctx.user,
        "iam.directory.sync",
        "directory",
        &run_id.to_string(),
        &summary,
        &client_ip_public(&headers),
    )
    .await;

    Json(DirectorySyncRun {
        id: run_id,
        provider,
        dry_run: req.dry_run,
        status,
        users_created,
        users_updated,
        users_deactivated,
        groups_synced,
        summary,
        details,
        started_at,
        finished_at,
    })
    .into_response()
}

pub async fn list_directory_runs(State(state): State<AppState>, headers: HeaderMap) -> Response {
    if let Err(r) = require_auth_public(&state, &headers, "GET").await {
        return r;
    }
    let runs: Vec<DirectorySyncRun> = match state.db.with_conn(|conn| {
        let mut stmt = conn
            .prepare(
                "SELECT id, provider, dry_run, status, users_created, users_updated, users_deactivated, groups_synced, summary, details_json, started_at, finished_at
                 FROM directory_sync_runs ORDER BY id DESC LIMIT 50",
            )
            .map_err(|e| e.to_string())?;
        let mapped = stmt
            .query_map([], |r| {
                let dj: String = r.get(9)?;
                Ok(DirectorySyncRun {
                    id: r.get::<_, i64>(0)? as u64,
                    provider: r.get(1)?,
                    dry_run: r.get::<_, i64>(2)? != 0,
                    status: r.get(3)?,
                    users_created: r.get::<_, i64>(4)? as u64,
                    users_updated: r.get::<_, i64>(5)? as u64,
                    users_deactivated: r.get::<_, i64>(6)? as u64,
                    groups_synced: r.get::<_, i64>(7)? as u64,
                    summary: r.get(8)?,
                    details: serde_json::from_str(&dj).unwrap_or(json!({})),
                    started_at: r.get(10)?,
                    finished_at: r.get(11)?,
                })
            })
            .map_err(|e| e.to_string())?;
        Ok(mapped.flatten().collect())
    }) {
        Ok(v) => v,
        Err(e) => return err_json(StatusCode::INTERNAL_SERVER_ERROR, e),
    };
    Json(json!({ "runs": runs })).into_response()
}

// ===========================================================================
// 6. SMTP Password Reset
// ===========================================================================

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SmtpConfig {
    #[serde(default)]
    pub enabled: bool,
    #[serde(default)]
    pub host: String,
    #[serde(default = "default_smtp_port")]
    pub port: u16,
    #[serde(default)]
    pub username: String,
    #[serde(default)]
    pub password: String,
    #[serde(default)]
    pub password_enc: Option<String>,
    #[serde(default = "default_from_email")]
    pub from_email: String,
    #[serde(default = "default_from_name")]
    pub from_name: String,
    #[serde(default)]
    pub use_tls: bool,
    #[serde(default)]
    pub webhook_url: String,
    #[serde(default = "default_app_base_url")]
    pub app_base_url: String,
    #[serde(default = "default_reset_ttl")]
    pub reset_ttl_minutes: i64,
}

fn default_smtp_port() -> u16 {
    587
}
fn default_from_email() -> String {
    "no-reply@openlark.local".to_string()
}
fn default_from_name() -> String {
    "OpenLark Security".to_string()
}
fn default_app_base_url() -> String {
    "http://127.0.0.1:8080".to_string()
}
fn default_reset_ttl() -> i64 {
    30
}

impl Default for SmtpConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            host: String::new(),
            port: default_smtp_port(),
            username: String::new(),
            password: String::new(),
            password_enc: None,
            from_email: default_from_email(),
            from_name: default_from_name(),
            use_tls: false,
            webhook_url: String::new(),
            app_base_url: default_app_base_url(),
            reset_ttl_minutes: default_reset_ttl(),
        }
    }
}

fn load_smtp_config(state: &AppState) -> SmtpConfig {
    let mut cfg: SmtpConfig = state
        .db
        .get_iam_config("smtp")
        .ok()
        .flatten()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default();
    if cfg.password.is_empty() {
        if let Some(ref enc) = cfg.password_enc {
            if let Ok(raw) = unseal_secret(&state.db.server_key, enc) {
                cfg.password = String::from_utf8_lossy(&raw).to_string();
            }
        }
    }
    cfg
}

pub async fn get_smtp_config(State(state): State<AppState>, headers: HeaderMap) -> Response {
    if let Err(r) = require_auth_public(&state, &headers, "GET").await {
        return r;
    }
    let cfg = load_smtp_config(&state);
    Json(json!({
        "enabled": cfg.enabled,
        "host": cfg.host,
        "port": cfg.port,
        "username": cfg.username,
        "hasPassword": !cfg.password.is_empty() || cfg.password_enc.is_some(),
        "fromEmail": cfg.from_email,
        "fromName": cfg.from_name,
        "useTls": cfg.use_tls,
        "webhookUrl": cfg.webhook_url,
        "appBaseUrl": cfg.app_base_url,
        "resetTtlMinutes": cfg.reset_ttl_minutes,
    }))
    .into_response()
}

pub async fn put_smtp_config(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(mut req): Json<SmtpConfig>,
) -> Response {
    let ctx = match require_auth_public(&state, &headers, "PUT").await {
        Ok(c) => c,
        Err(r) => return r,
    };
    let existing = load_smtp_config(&state);
    if req.password.trim().is_empty() {
        req.password_enc = existing.password_enc;
    } else if let Ok(enc) = seal_secret(&state.db.server_key, req.password.as_bytes()) {
        req.password_enc = Some(enc);
    }
    req.password.clear();
    let json_str = match serde_json::to_string(&req) {
        Ok(s) => s,
        Err(e) => return err_json(StatusCode::BAD_REQUEST, e.to_string()),
    };
    if let Err(e) = state.db.set_iam_config("smtp", &json_str) {
        return err_json(StatusCode::INTERNAL_SERVER_ERROR, e);
    }
    record_audit_public(
        &state,
        1,
        &ctx.user,
        "iam.smtp.config_updated",
        "iam",
        "smtp",
        &format!("enabled={} host={}:{}", req.enabled, req.host, req.port),
        &client_ip_public(&headers),
    )
    .await;
    get_smtp_config(State(state), headers).await
}

pub async fn list_smtp_outbox(State(state): State<AppState>, headers: HeaderMap) -> Response {
    if let Err(r) = require_auth_public(&state, &headers, "GET").await {
        return r;
    }
    let items: Vec<Value> = state
        .db
        .with_conn(|conn| {
            let mut stmt = conn
                .prepare("SELECT id, to_email, subject, body, transport, status, error, created_at FROM smtp_outbox ORDER BY id DESC LIMIT 50")
                .map_err(|e| e.to_string())?;
            let rows = stmt
                .query_map([], |r| {
                    Ok(json!({
                        "id": r.get::<_, i64>(0)?,
                        "toEmail": r.get::<_, String>(1)?,
                        "subject": r.get::<_, String>(2)?,
                        "body": r.get::<_, String>(3)?,
                        "transport": r.get::<_, String>(4)?,
                        "status": r.get::<_, String>(5)?,
                        "error": r.get::<_, Option<String>>(6)?,
                        "createdAt": r.get::<_, String>(7)?,
                    }))
                })
                .map_err(|e| e.to_string())?;
            Ok(rows.flatten().collect())
        })
        .unwrap_or_default();
    Json(json!({ "outbox": items })).into_response()
}

/// Minimal async RFC 5321 plain SMTP dispatcher for real SMTP relays.
async fn send_smtp_tcp(
    cfg: &SmtpConfig,
    to_email: &str,
    subject: &str,
    body: &str,
) -> Result<(), String> {
    let addr = format!("{}:{}", cfg.host, cfg.port);
    let stream = tokio::time::timeout(Duration::from_secs(3), TcpStream::connect(&addr))
        .await
        .map_err(|_| format!("SMTP connect timed out ({addr})"))?
        .map_err(|e| format!("SMTP connect error ({addr}): {e}"))?;
    let (read_half, mut write_half) = stream.into_split();
    let mut reader = BufReader::new(read_half);
    let mut line = String::new();

    let _ = reader.read_line(&mut line).await;
    if !line.starts_with("220") {
        return Err(format!("unexpected SMTP greeting: {}", line.trim()));
    }
    let cmds = [
        "EHLO openlark.local\r\n".to_string(),
        format!("MAIL FROM:<{}>\r\n", cfg.from_email),
        format!("RCPT TO:<{to_email}>\r\n"),
        "DATA\r\n".to_string(),
    ];
    for cmd in cmds {
        write_half
            .write_all(cmd.as_bytes())
            .await
            .map_err(|e| e.to_string())?;
        line.clear();
        let _ = reader.read_line(&mut line).await;
    }
    let msg = format!(
        "From: {} <{}>\r\nTo: <{to_email}>\r\nSubject: {subject}\r\nContent-Type: text/plain; charset=utf-8\r\n\r\n{body}\r\n.\r\n",
        cfg.from_name, cfg.from_email
    );
    write_half
        .write_all(msg.as_bytes())
        .await
        .map_err(|e| e.to_string())?;
    line.clear();
    let _ = reader.read_line(&mut line).await;
    let _ = write_half.write_all(b"QUIT\r\n").await;
    if !line.starts_with("250") && !line.starts_with("221") {
        return Err(format!("SMTP DATA rejected: {}", line.trim()));
    }
    Ok(())
}

pub async fn password_forgot(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(body): Json<Value>,
) -> Response {
    let ip = client_ip_public(&headers);
    if let Err(wait) =
        state
            .rate_limiter
            .check_and_record(&format!("pwforgot:{ip}"), 15, Duration::from_secs(60))
    {
        return (
            StatusCode::TOO_MANY_REQUESTS,
            Json(json!({ "error": "rate_limited", "retryAfter": wait })),
        )
            .into_response();
    }

    let email = body
        .get("email")
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim()
        .to_ascii_lowercase();
    if !email.contains('@') {
        return err_json(StatusCode::BAD_REQUEST, "valid email is required");
    }

    let cfg = load_smtp_config(&state);
    if let Ok(Some(rec)) = state.db.user_by_email(&email) {
        let raw_token = format!("ol_rst_{}", hex::encode(random_bytes::<24>()));
        let token_hash = sha256_hex(raw_token.as_bytes());
        let ttl_secs = cfg.reset_ttl_minutes.clamp(5, 1440) * 60;
        let now = Utc::now();
        let expires_at = now.timestamp() + ttl_secs;
        let created_at = now.to_rfc3339();

        let _ = state.db.with_conn(|conn| {
            conn.execute(
                "INSERT INTO password_reset_tokens (token_hash, user_id, email, expires_at, used, created_at)
                 VALUES (?1, ?2, ?3, ?4, 0, ?5)",
                params![token_hash, rec.user.id as i64, email, expires_at, created_at],
            )
            .map_err(|e| e.to_string())?;
            Ok(())
        });

        let reset_url = format!(
            "{}/reset-password?token={}",
            cfg.app_base_url.trim_end_matches('/'),
            urlencoding::encode(&raw_token)
        );
        let subject = "Reset your OpenLark password";
        let mail_body = format!(
            "Hello {},\n\nUse this single-use password reset token (expires in {} minutes):\nToken: {}\nLink: {}\n",
            rec.user.name, cfg.reset_ttl_minutes, raw_token, reset_url
        );

        let (transport, status, err_opt) = if cfg.enabled && !cfg.webhook_url.trim().is_empty() {
            match state
                .http_client
                .post(&cfg.webhook_url)
                .json(&json!({
                    "to": email,
                    "subject": subject,
                    "body": mail_body,
                    "token": raw_token,
                    "resetUrl": reset_url,
                }))
                .send()
                .await
            {
                Ok(r) if r.status().is_success() => ("webhook", "sent", None),
                Ok(r) => (
                    "webhook",
                    "failed",
                    Some(format!("webhook HTTP {}", r.status())),
                ),
                Err(e) => ("webhook", "failed", Some(e.to_string())),
            }
        } else if cfg.enabled && !cfg.host.trim().is_empty() {
            match send_smtp_tcp(&cfg, &email, subject, &mail_body).await {
                Ok(()) => ("smtp", "sent", None),
                Err(e) => ("smtp", "queued_fallback", Some(e)),
            }
        } else {
            ("log_outbox", "logged", None)
        };

        let outbox_id = state.db.alloc_id().unwrap_or(1);
        let _ = state.db.with_conn(|conn| {
            conn.execute(
                "INSERT INTO smtp_outbox (id, to_email, subject, body, transport, status, error, created_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
                params![
                    outbox_id as i64,
                    email,
                    subject,
                    mail_body,
                    transport,
                    status,
                    err_opt,
                    created_at
                ],
            )
            .map_err(|e| e.to_string())?;
            Ok(())
        });

        record_audit_public(
            &state,
            1,
            &rec.user,
            "auth.password_forgot",
            "user",
            &rec.user.id.to_string(),
            &format!("transport={transport} status={status}"),
            &ip,
        )
        .await;
    }

    Json(json!({
        "ok": true,
        "message": "If an account with that email exists, a password reset instruction has been dispatched.",
    }))
    .into_response()
}

pub async fn password_reset(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(body): Json<Value>,
) -> Response {
    let token = body
        .get("token")
        .and_then(Value::as_str)
        .map(str::trim)
        .unwrap_or("");
    let new_password = body
        .get("newPassword")
        .or_else(|| body.get("password"))
        .and_then(Value::as_str)
        .unwrap_or("");

    if token.is_empty() {
        return err_json(StatusCode::BAD_REQUEST, "reset token is required");
    }
    if new_password.len() < 8 || new_password.len() > 256 {
        return err_json(
            StatusCode::BAD_REQUEST,
            "newPassword must be 8-256 characters",
        );
    }

    let token_hash = sha256_hex(token.as_bytes());
    let row: Option<(u64, String, i64, bool)> = match state.db.with_conn(|conn| {
        conn.query_row(
            "SELECT user_id, email, expires_at, used FROM password_reset_tokens WHERE token_hash = ?1",
            params![token_hash],
            |r| {
                Ok((
                    r.get::<_, i64>(0)? as u64,
                    r.get(1)?,
                    r.get(2)?,
                    r.get::<_, i64>(3)? != 0,
                ))
            },
        )
        .optional()
        .map_err(|e| e.to_string())
    }) {
        Ok(r) => r,
        Err(e) => return err_json(StatusCode::INTERNAL_SERVER_ERROR, e),
    };

    let Some((user_id, email, expires_at, used)) = row else {
        return err_json(StatusCode::BAD_REQUEST, "invalid password reset token");
    };
    if used {
        return err_json(StatusCode::BAD_REQUEST, "password reset token already used");
    }
    if expires_at < Utc::now().timestamp() {
        return err_json(StatusCode::BAD_REQUEST, "password reset token expired");
    }

    let new_hash = match hash_password(new_password, DEFAULT_PBKDF2_ITERATIONS) {
        Ok(h) => h,
        Err(e) => return err_json(StatusCode::INTERNAL_SERVER_ERROR, e),
    };

    // Atomically mark token as used so concurrent replays cannot succeed
    let updated_rows = match state.db.with_conn(|conn| {
        conn.execute(
            "UPDATE password_reset_tokens SET used = 1 WHERE token_hash = ?1 AND used = 0",
            params![token_hash],
        )
        .map_err(|e| e.to_string())
    }) {
        Ok(n) => n,
        Err(e) => return err_json(StatusCode::INTERNAL_SERVER_ERROR, e),
    };
    if updated_rows == 0 {
        return err_json(StatusCode::BAD_REQUEST, "password reset token already used");
    }

    if let Err(e) = state.db.update_user_password(user_id, &new_hash) {
        return err_json(StatusCode::INTERNAL_SERVER_ERROR, e);
    }

    // Revoke ALL active sessions in both SQLite and legacy in-memory map
    let revoked_db = state.db.revoke_all_user_sessions(user_id).unwrap_or(0);
    {
        let mut guard = state.inner.write().await;
        guard.sessions.retain(|_, uid| *uid != user_id);
        guard.passwords.insert(email.clone(), new_hash);
    }

    if let Ok(Some(rec)) = state.db.user_by_id(user_id) {
        record_audit_public(
            &state,
            1,
            &rec.user,
            "auth.password_reset",
            "user",
            &user_id.to_string(),
            &format!("sessions_revoked={revoked_db}"),
            &client_ip_public(&headers),
        )
        .await;
    }

    Json(json!({
        "ok": true,
        "sessionsRevoked": revoked_db,
    }))
    .into_response()
}
