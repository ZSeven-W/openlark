//! Scoped credentials isolate Agent clients from the legacy general-purpose MCP
//! endpoint and from personal access tokens. The owner manages grants through
//! an authenticated user session. Bearers never enter workspace snapshots.
use crate::{
    routes::verified_credential,
    security::{random_bytes, seal_secret, sha256_hex, unseal_secret},
    state::AppState,
};
use axum::{
    extract::{DefaultBodyLimit, State},
    http::{header, HeaderMap, StatusCode},
    response::{IntoResponse, Response},
    routing::post,
    Json, Router,
};
use openlark_core::{
    hub::{
        agents::{Fault, Grant, OwnerOp, OwnerRequest, Result, Scope, Wire},
        now,
    },
    WorkspaceSnapshot,
};
use rusqlite::{params, OptionalExtension};
use serde_json::{json, Value};

const SCHEMA: &str = "CREATE TABLE IF NOT EXISTS ol_agent_grants (
    digest TEXT PRIMARY KEY NOT NULL, owner INTEGER NOT NULL,
    workspace INTEGER NOT NULL, grant_id TEXT NOT NULL, serial INTEGER NOT NULL, expires INTEGER NOT NULL,
    body TEXT NOT NULL, UNIQUE(owner,workspace,grant_id)
)";

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/api/agents/manage", post(manage))
        .route("/api/agents", post(call))
        .layer(DefaultBodyLimit::max(65536))
}

fn answer(data: Result<Value>) -> Response {
    let mut res = match data {
        Ok(Value::Null) => StatusCode::ACCEPTED.into_response(),
        Ok(value) => Json(value).into_response(),
        Err(err) => (
            StatusCode::from_u16(err.status()).unwrap_or(StatusCode::FORBIDDEN),
            Json(json!({"error":err.message()})),
        )
            .into_response(),
    };
    res.headers_mut().insert(
        header::CACHE_CONTROL,
        header::HeaderValue::from_static("private, no-store"),
    );
    res
}

struct Record {
    owner: u64,
    grant: Grant,
    serial: u64,
}

fn encoded(app: &AppState, grant: &Grant) -> Result<String> {
    let bytes = serde_json::to_vec(grant).map_err(|_| Fault::Storage)?;
    seal_secret(&app.db.server_key, &bytes).map_err(|_| Fault::Storage)
}
fn decoded(app: &AppState, body: &str) -> Result<Grant> {
    let bytes = unseal_secret(&app.db.server_key, body).map_err(|_| Fault::Storage)?;
    serde_json::from_slice(&bytes).map_err(|_| Fault::Storage)
}

fn list(app: &AppState, owner: u64, w: u64) -> Result<Value> {
    let rows=app.db.with_conn(|conn|{
        conn.execute_batch(SCHEMA).map_err(|e|e.to_string())?;
        let mut stmt=conn.prepare("SELECT body FROM ol_agent_grants WHERE owner=? AND workspace=? AND expires>unixepoch() ORDER BY rowid DESC LIMIT 100").map_err(|e|e.to_string())?;
        let iter=stmt.query_map(params![owner,w],|r|r.get::<_,String>(0)).map_err(|e|e.to_string())?;
        iter.collect::<rusqlite::Result<Vec<_>>>().map_err(|e|e.to_string())
    }).map_err(|_|Fault::Storage)?;
    let grants = rows
        .iter()
        .map(|body| decoded(app, body).map(|g| g.info(now())))
        .collect::<Result<Vec<_>>>()?;
    Ok(json!({"grants":grants}))
}

fn lookup(app: &AppState, selector: Option<(u64, u64)>, key: &str) -> Result<Record> {
    let row=app.db.with_conn(|conn| {
        conn.execute_batch(SCHEMA).map_err(|e|e.to_string())?;
        let read=|r:&rusqlite::Row<'_>|Ok((r.get::<_,u64>(0)?,r.get::<_,u64>(1)?,r.get::<_,String>(2)?));
        if let Some((uid,ws))=selector {
            conn.query_row("SELECT owner,serial,body FROM ol_agent_grants WHERE owner=? AND workspace=? AND grant_id=?",
                params![uid,ws,key],read)
        } else {
            conn.query_row("SELECT owner,serial,body FROM ol_agent_grants WHERE digest=?",[key],read)
        }.optional().map_err(|e|e.to_string())
    }).map_err(|_|Fault::Storage)?.ok_or(Fault::Denied)?;
    Ok(Record {
        owner: row.0,
        serial: row.1,
        grant: decoded(app, &row.2)?,
    })
}

// A simultaneous revocation/approval or second redemption defeats this
// compare-and-swap. Never return the candidate response when it fails.
fn persist(app: &AppState, record: Record) -> Result<()> {
    let body = encoded(app, &record.grant)?;
    let count = app.db.with_conn(|conn| {
        let grant = &record.grant;
        if grant.revoked {
            conn.execute(
                "DELETE FROM ol_agent_grants WHERE grant_id=? AND owner=? AND workspace=? AND serial=?",
                params![grant.id,record.owner,grant.workspace,record.serial],
            )
        } else {
            conn.execute(
                "UPDATE ol_agent_grants SET body=?,serial=serial+1
                 WHERE grant_id=? AND owner=? AND workspace=? AND serial=? AND expires>unixepoch()",
                params![body, grant.id, record.owner, grant.workspace, record.serial],
            )
        }.map_err(|e| e.to_string())
    }).map_err(|_| Fault::Storage)?;
    if count != 1 {
        return Err(Fault::Stale);
    }
    Ok(())
}

fn access<'a>(app: &AppState, s: &'a WorkspaceSnapshot, owner: u64, w: u64) -> Result<Scope<'a>> {
    if !matches!(app.db.user_by_id(owner), Ok(Some(_))) {
        return Err(Fault::Denied);
    }
    let own = s
        .workspaces
        .iter()
        .any(|ws| ws.id == w && ws.owner_id == owner);
    let allowed = crate::teams::allowed_docs(app, owner, s, w).map_err(|_| Fault::Denied)?;
    Ok(Scope {
        snapshot: s,
        workspace: w,
        owner: own,
        allowed,
        now: now(),
    })
}

async fn owner_op(app: &AppState, uid: u64, req: OwnerRequest) -> Result<Value> {
    let w = req.workspace;
    if matches!(req.op, OwnerOp::List) {
        return list(app, uid, w);
    }
    let _acl = crate::teams::WRITES.lock().await;
    let guard = app.inner.read().await;
    // The owner retains the right to destroy a grant after losing project access.
    let scope = if matches!(req.op, OwnerOp::Revoke) {
        Scope {
            snapshot: &guard.snapshot,
            workspace: w,
            owner: false,
            allowed: Default::default(),
            now: now(),
        }
    } else {
        access(app, &guard.snapshot, uid, w)?
    };
    if matches!(req.op, OwnerOp::Grant { .. }) {
        let grant = Grant::issue(&scope, hex::encode(random_bytes::<16>()), req.op)?;
        let token = format!("ola_{}", hex::encode(random_bytes::<32>()));
        let hash = sha256_hex(token.as_bytes());
        let sealed = encoded(app, &grant)?;
        let count=app.db.with_conn(|conn|{
            conn.execute_batch(SCHEMA).map_err(|e|e.to_string())?;
            conn.execute("DELETE FROM ol_agent_grants WHERE owner=? AND expires<=unixepoch()", [uid])
                .map_err(|e|e.to_string())?;
            conn.execute("INSERT INTO ol_agent_grants (digest,owner,workspace,grant_id,body,serial,expires)
                SELECT ?1,?2,?3,?4,?5,1,?6 WHERE (SELECT COUNT(*) FROM ol_agent_grants WHERE owner=?2 AND workspace=?3)<100",
                params![hash,uid,w,grant.id,sealed,grant.expires]).map_err(|e|e.to_string())
        }).map_err(|_|Fault::Storage)?;
        if count != 1 {
            return Err(Fault::Full);
        }
        return Ok(json!({"grant":grant.info(scope.now),"token":token}));
    }
    let mut record = lookup(app, Some((uid, w)), &req.id)?;
    let result = record.grant.manage(&scope, req.op)?;
    persist(app, record)?;
    Ok(result)
}

async fn manage(State(app): State<AppState>, h: HeaderMap, Json(body): Json<Value>) -> Response {
    let ctx = match verified_credential(&app, &h, "POST") {
        Ok(Some(user)) if user.session_hash.is_some() => user,
        Ok(Some(_)) => return answer(Err(Fault::Denied)),
        Ok(None) => return StatusCode::UNAUTHORIZED.into_response(),
        Err(res) => return res,
    };
    let q = match OwnerRequest::parse(body) {
        Ok(q) => q,
        Err(e) => return answer(Err(e)),
    };
    answer(owner_op(&app, ctx.user.id, q).await)
}

async fn invoke(app: &AppState, token: &str, body: Value) -> Result<Value> {
    let wire = Wire::parse(body)?;
    let _acl = crate::teams::WRITES.lock().await;
    let guard = app.inner.read().await;
    let mut record = lookup(app, None, &sha256_hex(token.as_bytes()))?;
    let w = record.grant.workspace;
    let scope = access(app, &guard.snapshot, record.owner, w)?;
    let result = wire.run(&mut record.grant, &scope)?;
    if access(app, &guard.snapshot, record.owner, w)?.allowed != scope.allowed {
        return Err(Fault::Stale);
    }
    persist(app, record)?;
    Ok(result)
}

pub(crate) async fn call(
    State(app): State<AppState>,
    h: HeaderMap,
    Json(body): Json<Value>,
) -> Response {
    let Some(token) = crate::mcp::agent_bearer(&h) else {
        return StatusCode::UNAUTHORIZED.into_response();
    };
    if h.get_all(header::AUTHORIZATION).iter().count() != 1
        || token.len() != 68
        || !token[4..].bytes().all(|b| b.is_ascii_hexdigit())
    {
        return StatusCode::UNAUTHORIZED.into_response();
    }
    if app
        .rate_limiter
        .check_and_record(
            &format!("agent:{}", sha256_hex(token.as_bytes())),
            120,
            std::time::Duration::from_secs(60),
        )
        .is_err()
    {
        return answer(Err(Fault::Full));
    }
    answer(invoke(&app, token, body).await)
}

#[cfg(test)]
mod tests;
