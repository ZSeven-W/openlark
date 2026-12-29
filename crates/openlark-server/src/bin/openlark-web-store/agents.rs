//! Same user-authorized grants as self-hosting. Owner requests use the cloud
//! ticket. Agent calls use a distinct bearer whose digest selects the account.
//! Do not make this route an alias for the authenticated snapshot endpoint.
use super::{db, workspace, Error, Result, Space, Storage};
use axum::{
    body::Bytes,
    extract::{DefaultBodyLimit, State},
    http::{header, HeaderMap, StatusCode, Uri},
    response::{IntoResponse, Response},
    routing::post,
    Json, Router,
};
use mysql::prelude::Queryable;
use openlark_core::{
    hub::{
        agents::{Fault, Grant, OwnerOp, OwnerRequest, Scope, Wire},
        now, teams,
    },
    WorkspaceSnapshot,
};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::sync::Arc;

/// Both paths intentionally share the same scoped protocol. No legacy MCP
/// tools or session-management handlers are registered on this listener.
pub(super) fn router() -> Router<Arc<Storage>> {
    Router::new()
        .route("/api/agents", post(call))
        .route("/api/mcp", post(call))
        .layer(DefaultBodyLimit::max(65536))
        .layer(axum::middleware::map_response(private_response))
}

// Wrap the entire route including extractor failures and owner grant creation.
pub(super) async fn private_response(mut response: Response) -> Response {
    response.headers_mut().insert(
        header::CACHE_CONTROL,
        header::HeaderValue::from_static("private, no-store"),
    );
    response
}

fn fault(error: Fault) -> Error {
    match error {
        Fault::Storage => Error::Storage,
        Fault::Denied => Error::Unauthorized,
        Fault::Full => Error::Busy,
        Fault::Missing => Error::Missing,
        Fault::Stale => Error::Conflict,
        Fault::BadRequest => Error::BadInput,
    }
}

struct Row {
    space: Space,
    serial: u64,
    grant: Grant,
}

fn context(space: Space, id: &str) -> String {
    format!("agents/{}/{id}", hex::encode(space))
}

fn decode(store: &Storage, space: Space, id: &str, body: &[u8]) -> Result<Grant> {
    let bytes = store.vault.open(&context(space, id), body)?;
    let grant: Grant = serde_json::from_slice(&bytes).map_err(|_| Error::Data)?;
    if grant.id != id {
        return Err(Error::Data);
    }
    Ok(grant)
}

fn encode(store: &Storage, space: Space, g: &Grant) -> Result<Vec<u8>> {
    let bytes = serde_json::to_vec(g).map_err(|_| Error::Data)?;
    store.vault.seal(&context(space, &g.id), &bytes)
}

// Read the authoritative workspace again for every call. Match its revision
// *and* the grant's serial inside the commit that authorizes a disclosure.
async fn persist(store: &Storage, row: Row, revision: u64) -> Result<()> {
    let sealed = encode(store, row.space, &row.grant)?;
    let space = row.space;
    store
        .db
        .run(move |c| {
            let mut tx = c
                .start_transaction(mysql::TxOpts::default())
                .map_err(db::db_error)?;
            let current = db::lock_usage(&mut tx, space)?.0;
            if current != revision {
                return Err(Error::Conflict);
            }
            if row.grant.revoked {
                tx.exec_drop(
                    "DELETE FROM ol_web_agent_grants WHERE space_id=? AND grant_id=? AND serial=?",
                    (&space[..], row.grant.id, row.serial),
                )
                .map_err(db::db_error)?;
            } else {
                tx.exec_drop(
                    "UPDATE ol_web_agent_grants SET sealed_body=?,serial=serial+1
                WHERE space_id=? AND grant_id=? AND serial=? AND expires>UNIX_TIMESTAMP()",
                    (sealed, &space[..], row.grant.id, row.serial),
                )
                .map_err(db::db_error)?;
            }
            if tx.affected_rows() != 1 {
                return Err(Error::Conflict);
            }
            tx.commit().map_err(db::db_error)
        })
        .await
}

fn scope(s: &WorkspaceSnapshot, workspace: u64) -> Scope<'_> {
    Scope {
        snapshot: s,
        workspace,
        owner: true,
        allowed: teams::owned_docs(s, workspace),
        now: now(),
    }
}

async fn inspect_list(store: &Storage, space: Space, w: u64) -> Result<Json<Value>> {
    let rows:Vec<(String,Vec<u8>)>=store.db.run(move |conn|{
        conn.exec("SELECT grant_id,sealed_body FROM ol_web_agent_grants
            WHERE space_id=? AND workspace_id=? AND expires>UNIX_TIMESTAMP() ORDER BY expires DESC LIMIT 100",
            (&space[..],w)).map_err(db::db_error)
    }).await?;
    let grants = rows
        .iter()
        .map(|(id, body)| decode(store, space, id, body).map(|g| g.info(now())))
        .collect::<Result<Vec<_>>>()?;
    Ok(Json(json!({"grants":grants})))
}

pub(super) async fn owner(store: Arc<Storage>, space: Space, body: Value) -> Result<Json<Value>> {
    let request = OwnerRequest::parse(body).map_err(fault)?;
    let w = request.workspace;
    if matches!(request.op, OwnerOp::List) {
        return inspect_list(&store, space, w).await;
    }
    // Grant revocation is independent of the current notebook or project.
    if matches!(request.op, OwnerOp::Revoke) {
        let id = request.id;
        let found=store.db.run(move |conn|{
            conn.exec_drop("DELETE FROM ol_web_agent_grants WHERE space_id=? AND workspace_id=? AND grant_id=?",
                (&space[..],w,id)).map_err(db::db_error)?;
            Ok(conn.affected_rows())
        }).await?;
        if found != 1 {
            return Err(Error::Missing);
        }
        return inspect_list(&store, space, w).await;
    }
    let (rev, snapshot) = workspace::load(&store, space).await?;
    let s = snapshot.ok_or(Error::Missing)?;
    let scope = scope(&s, w);
    if matches!(request.op, OwnerOp::Grant { .. }) {
        let id = hex::encode(rand::random::<[u8; 16]>());
        let grant = Grant::issue(&scope, id.clone(), request.op).map_err(fault)?;
        let token = format!("ola_{}", hex::encode(rand::random::<[u8; 32]>()));
        let hash = Sha256::digest(token.as_bytes()).to_vec();
        let body = encode(&store, space, &grant)?;
        let expires = grant.expires;
        store.db.run(move |conn|{
            let mut tx=conn.start_transaction(mysql::TxOpts::default()).map_err(db::db_error)?;
            if db::lock_usage(&mut tx,space)?.0!=rev{return Err(Error::Conflict)}
            tx.exec_drop("DELETE FROM ol_web_agent_grants WHERE space_id=? AND expires<=UNIX_TIMESTAMP()",(&space[..],)).map_err(db::db_error)?;
            let n:u64=tx.exec_first("SELECT COUNT(*) FROM ol_web_agent_grants WHERE space_id=?",(&space[..],))
                .map_err(db::db_error)?.ok_or(Error::Storage)?;
            if n>=100{return Err(Error::Busy)}
            tx.exec_drop("INSERT INTO ol_web_agent_grants (digest,space_id,grant_id,workspace_id,expires,sealed_body,serial)
                VALUES (?,?,?,?,?,?,1)",(hash,&space[..],id,w,expires,body)).map_err(db::db_error)?;
            tx.commit().map_err(db::db_error)
        }).await?;
        return Ok(Json(json!({"grant":grant.info(scope.now),"token":token})));
    }
    let id = request.id.clone();
    let (serial,body):(u64,Vec<u8>)=store.db.run(move |conn|{
        conn.exec_first("SELECT serial,sealed_body FROM ol_web_agent_grants WHERE space_id=? AND workspace_id=? AND grant_id=? AND expires>UNIX_TIMESTAMP()",
            (&space[..],w,id)).map_err(db::db_error)?.ok_or(Error::Missing)
    }).await?;
    let mut grant = decode(&store, space, &request.id, &body)?;
    let result = grant.manage(&scope, request.op).map_err(fault)?;
    persist(
        &store,
        Row {
            space,
            serial,
            grant,
        },
        rev,
    )
    .await?;
    Ok(Json(result))
}

fn credential(h: &HeaderMap) -> Result<&str> {
    if h.contains_key(header::COOKIE)
        || h.contains_key(header::ORIGIN)
        || h.get_all(header::AUTHORIZATION).iter().count() != 1
        || h.contains_key("sec-fetch-site")
        || h.contains_key("x-openlark-ticket")
    {
        return Err(Error::Unauthorized);
    }
    h.get(header::AUTHORIZATION)
        .and_then(|h| h.to_str().ok())
        .and_then(|v| v.split_once(' '))
        .and_then(|(scheme, token)| {
            scheme
                .eq_ignore_ascii_case("bearer")
                .then_some(token.trim())
        })
        .filter(|t| {
            t.starts_with("ola_") && t.len() == 68 && t[4..].bytes().all(|b| b.is_ascii_hexdigit())
        })
        .ok_or(Error::Unauthorized)
}

async fn access(store: &Storage, h: &HeaderMap, body: &[u8]) -> Result<Value> {
    let hash = Sha256::digest(credential(h)?.as_bytes()).to_vec();
    let input =
        Wire::parse(serde_json::from_slice(body).map_err(|_| Error::BadInput)?).map_err(fault)?;
    let _slot = store.transfers.try_acquire().map_err(|_| Error::Busy)?;
    let (owner,id,serial,body):(Vec<u8>,String,u64,Vec<u8>)=store.db.run(move|conn|{
        conn.exec_first("SELECT space_id,grant_id,serial,sealed_body FROM ol_web_agent_grants WHERE digest=? AND expires>UNIX_TIMESTAMP()", (hash,))
            .map_err(db::db_error)?.ok_or(Error::Unauthorized)
    }).await?;
    let space: Space = owner.try_into().map_err(|_| Error::Data)?;
    let mut grant = decode(store, space, &id, &body)?;
    let (rev, snapshot) = workspace::load(store, space).await?;
    let s = snapshot.ok_or(Error::Missing)?;
    let bound = scope(&s, grant.workspace);
    let result = input.run(&mut grant, &bound).map_err(fault)?;
    persist(
        store,
        Row {
            space,
            serial,
            grant,
        },
        rev,
    )
    .await?;
    Ok(result)
}

async fn call(State(store): State<Arc<Storage>>, uri: Uri, h: HeaderMap, body: Bytes) -> Response {
    if uri.query().is_some() {
        return Error::BadInput.into_response();
    }
    match access(&store, &h, &body).await {
        Ok(Value::Null) => StatusCode::ACCEPTED.into_response(),
        Ok(value) => Json(value).into_response(),
        Err(err) => err.into_response(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hosted_http_preview_can_be_redeemed_once_by_mcp() {
        let mut s = openlark_core::hosted::workspace(None, "Owner".into(), "2026".into());
        openlark_core::project::add_note(&mut s, None, "event.md", "Summit42 confirmed 13 seats");
        let bound = scope(&s, 1);
        let request = OwnerRequest::parse(json!({
            "workspace":1,"op":"grant","name":"Reviewer","model":"test"
        }))
        .unwrap();
        let mut grant = Grant::issue(&bound, "a".repeat(32), request.op).unwrap();
        let pending = Wire::parse(json!({
            "op":"recall","query":{"task":"Summit42","model":"test"}
        }))
        .unwrap()
        .run(&mut grant, &bound)
        .unwrap();
        assert_eq!(pending["status"], "pending");
        assert!(!pending.to_string().contains("seats"));
        let preview = pending["preview"].as_str().unwrap();
        grant
            .manage(
                &bound,
                OwnerOp::Approve {
                    preview: preview.into(),
                    selected: Default::default(),
                },
            )
            .unwrap();
        let read = || {
            Wire::parse(json!({
                "jsonrpc":"2.0","id":3,"method":"tools/call",
                "params":{"name":"knowledge_read","arguments":{"preview":preview}}
            }))
            .unwrap()
        };
        let result = read().run(&mut grant, &bound).unwrap();
        assert_eq!(result["result"]["structuredContent"]["status"], "ready");
        assert!(
            result["result"]["structuredContent"]["evidence"][0]["snippet"]
                .as_str()
                .unwrap()
                .contains("13 seats")
        );
        assert_eq!(
            read().run(&mut grant, &bound).unwrap()["result"]["isError"],
            true
        );
    }

    #[test]
    fn require_one_independent_bearer_and_no_user_identity() {
        let mut h = HeaderMap::new();
        assert!(credential(&h).is_err());
        let token = format!("ola_{}", "a".repeat(64));
        let auth = format!("bearer {token}")
            .parse::<header::HeaderValue>()
            .unwrap();
        h.insert(header::AUTHORIZATION, auth.clone());
        assert_eq!(credential(&h).unwrap(), token);
        for name in ["cookie", "origin", "sec-fetch-site", "x-openlark-ticket"] {
            h.insert(name, header::HeaderValue::from_static("blocked"));
            assert!(credential(&h).is_err());
            h.remove(name);
        }
        h.append(header::AUTHORIZATION, auth);
        assert!(credential(&h).is_err());
    }

    #[tokio::test]
    async fn prohibit_caching_on_grant_success_and_error() {
        for status in [
            StatusCode::OK,
            StatusCode::ACCEPTED,
            StatusCode::UNAUTHORIZED,
            StatusCode::PAYLOAD_TOO_LARGE,
        ] {
            let response = private_response(status.into_response()).await;
            assert_eq!(
                response.headers()[header::CACHE_CONTROL],
                "private, no-store"
            );
            assert_eq!(response.status(), status);
        }
    }
}
