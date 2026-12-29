//! Team grants are independent of directory records, server roles and PATs.
//! All checks happen before returning content; a grant revision is not a bearer.
pub(crate) mod legacy;
use crate::{routes::verified_credential, AppState};
use axum::{
    extract::State,
    http::{header, HeaderMap, StatusCode},
    response::{IntoResponse, Response},
    routing::post,
    Json, Router,
};
use openlark_core::{
    hub::{
        now,
        teams::{self, Error, Listing, Membership, Operation},
    },
    WorkspaceSnapshot,
};
use rusqlite::{params, OptionalExtension};
use serde_json::{json, Value};
use std::collections::BTreeSet;
use uuid::Uuid;

pub fn router() -> Router<AppState> {
    Router::new().route("/api/teams", post(command))
}

// A team write can enter the asynchronous CRDT hub. Serialize it with
// revocations so revoking a grant cannot race with an accepted edit.
pub(crate) static WRITES: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

fn connection<T>(
    state: &AppState,
    operation: impl FnOnce(&rusqlite::Connection) -> rusqlite::Result<T>,
) -> Result<T, String> {
    state.db.with_conn(|conn| {
        conn.execute_batch(
            "CREATE TABLE IF NOT EXISTS team_memberships (
            id TEXT PRIMARY KEY, owner INTEGER NOT NULL, member INTEGER NOT NULL,
            workspace INTEGER NOT NULL, generation INTEGER NOT NULL, payload TEXT NOT NULL,
            UNIQUE(owner, member, workspace)
        );
        CREATE INDEX IF NOT EXISTS team_member_account ON team_memberships(member);",
        )
        .map_err(|e| e.to_string())?;
        operation(conn).map_err(|e| e.to_string())
    })
}

fn records(state: &AppState, uid: u64) -> Result<Vec<Membership>, String> {
    let rows = connection(state, |conn| {
        let mut stmt = conn.prepare(
            "SELECT payload FROM team_memberships WHERE owner=?1 OR member=?1 ORDER BY rowid DESC",
        )?;
        let rows = stmt.query_map([uid as i64], |r| r.get::<_, String>(0))?;
        rows.collect::<Result<Vec<_>, _>>()
    })?;
    rows.into_iter()
        .map(|s| serde_json::from_str(&s).map_err(|_| "Invalid team record".into()))
        .collect()
}

fn owner(s: &WorkspaceSnapshot, workspace: u64) -> Option<u64> {
    s.workspaces
        .iter()
        .find(|w| w.id == workspace)
        .map(|w| w.owner_id)
}

/// Called by the Agent gateway on each recall and again before dispatch.
pub fn allowed_docs(
    state: &AppState,
    user_id: u64,
    snapshot: &WorkspaceSnapshot,
    workspace_id: u64,
) -> Result<BTreeSet<u64>, String> {
    let Some(owner_id) = owner(snapshot, workspace_id) else {
        return Ok(BTreeSet::new());
    };
    if user_id == owner_id {
        return Ok(teams::owned_docs(snapshot, workspace_id));
    }
    let actor = user_id.to_string();
    let mut ids = BTreeSet::new();
    for record in records(state, user_id)? {
        if record.workspace == workspace_id
            && record.owner == owner_id.to_string()
            && record.member == actor
            && record.accepted
        {
            ids.extend(
                record
                    .permissions(&actor, snapshot, now())
                    .map_err(|_| "Team permission invalid")?
                    .into_keys(),
            );
        }
    }
    // Agent retrieval sees full objects. Summary-only review rights never
    // confer access to the underlying workbook, slide deck or board.
    Ok(snapshot
        .docs
        .iter()
        .filter(|d| d.kind == "doc" && ids.contains(&d.id))
        .map(|d| d.id)
        .collect())
}

fn fault(e: Error) -> StatusCode {
    match e {
        Error::Forbidden => StatusCode::FORBIDDEN,
        Error::Invalid => StatusCode::BAD_REQUEST,
        Error::Conflict => StatusCode::CONFLICT,
        Error::TooLarge => StatusCode::PAYLOAD_TOO_LARGE,
    }
}

type Reply = Result<Value, StatusCode>;
const STORAGE: StatusCode = StatusCode::SERVICE_UNAVAILABLE;
const DENIED: StatusCode = StatusCode::FORBIDDEN;

fn fetch(state: &AppState, actor: &str, op: &Operation) -> Result<Membership, StatusCode> {
    let (id, _) = op.target().ok_or(DENIED)?;
    let raw = connection(state, |conn| {
        conn.query_row(
            "SELECT payload FROM team_memberships WHERE id=?1 AND (owner=?2 OR member=?2)",
            params![id, actor],
            |row| row.get::<_, String>(0),
        )
        .optional()
    })
    .map_err(|_| STORAGE)?
    .ok_or(DENIED)?;
    let m: Membership = serde_json::from_str(&raw).map_err(|_| STORAGE)?;
    m.check(actor, op).map_err(fault)?;
    Ok(m)
}

fn listing(state: &AppState, uid: u64) -> Reply {
    let account = uid.to_string();
    let memberships = records(state, uid)
        .map_err(|_| STORAGE)?
        .iter()
        .filter_map(|m| m.visible_for(&account, now()))
        .collect();
    Ok(json!(Listing {
        account,
        memberships
    }))
}

fn create(state: &AppState, record: &Membership) -> Result<(), StatusCode> {
    let body = serde_json::to_string(record).map_err(|_| STORAGE)?;
    let inserted = connection(state, |conn| {
        let tx = conn.unchecked_transaction()?;
        let result = tx.execute(
            "INSERT OR IGNORE INTO team_memberships (id,owner,member,workspace,generation,payload)
         VALUES (?1,?2,?3,?4,?5,?6)",
            params![
                record.id,
                record.owner,
                record.member,
                record.workspace as i64,
                record.generation as i64,
                body
            ],
        )?;
        if result == 1 {
            tx.execute(
                "INSERT OR IGNORE INTO kv_meta (key,value) VALUES (?1,?2)",
                params![
                    format!("team:protected:{}", record.workspace),
                    record.workspace.to_string()
                ],
            )?;
        }
        tx.commit()?;
        Ok(result)
    })
    .map_err(|_| STORAGE)?;
    if inserted != 1 {
        return Err(StatusCode::CONFLICT);
    }
    Ok(())
}

fn save(
    state: &AppState,
    record: &Membership,
    previous: u64,
    delete: bool,
) -> Result<(), StatusCode> {
    let body = serde_json::to_string(record).map_err(|_| STORAGE)?;
    let updated=connection(state,|conn|if delete {
        conn.execute("DELETE FROM team_memberships WHERE id=?1 AND generation=?2", params![record.id,previous as i64])
    } else {
        conn.execute("UPDATE team_memberships SET generation=?3,payload=?4 WHERE id=?1 AND generation=?2",params![record.id,previous as i64,record.generation as i64,body])
    }).map_err(|_|STORAGE)?;
    if updated != 1 {
        return Err(StatusCode::CONFLICT);
    }
    Ok(())
}

async fn perform(state: &AppState, uid: u64, op: Operation) -> Reply {
    let actor = uid.to_string();
    let _write = if op.read_only() {
        None
    } else {
        Some(WRITES.lock().await)
    };
    if matches!(op, Operation::List) {
        return listing(state, uid);
    }
    let view = state.inner.read().await;
    let s = &view.snapshot;
    if let Operation::Invite {
        member,
        workspace,
        share,
    } = &op
    {
        if owner(s, *workspace) != Some(uid) {
            return Err(DENIED);
        }
        let target = if let Ok(id) = member.parse::<u64>() {
            state.db.user_by_id(id)
        } else {
            state.db.user_by_email(member)
        };
        let recipient = target
            .map_err(|_| STORAGE)?
            .ok_or(StatusCode::NOT_FOUND)?
            .user
            .id;
        let record = Membership::invite(
            Uuid::new_v4().to_string(),
            actor,
            recipient.to_string(),
            *workspace,
            share,
            s,
            now(),
        )
        .map_err(fault)?;
        create(state, &record)?;
        return listing(state, uid);
    }
    let mut record = fetch(state, &actor, &op)?;
    let workspace = record.workspace;
    if !matches!(&op, Operation::Leave { .. } | Operation::Revoke { .. })
        && owner(s, workspace).map(|o| o.to_string()).as_ref() != Some(&record.owner)
    {
        return Err(DENIED);
    }
    match &op {
        Operation::Browse { query, .. } => {
            let entries = record.browse(&actor, s, now(), query).map_err(fault)?;
            Ok(json!({"entries":entries}))
        }
        Operation::Read { doc, .. } => {
            let preview = record.preview(&actor, s, now(), *doc).map_err(fault)?;
            Ok(json!({"preview":preview}))
        }
        Operation::Edit {
            doc,
            revision,
            body,
            ..
        } => {
            let preview = record.preview(&actor, s, now(), *doc).map_err(fault)?;
            if !preview.role.can_edit() {
                return Err(DENIED);
            }
            if body.len() > 128 * 1024 {
                return Err(StatusCode::PAYLOAD_TOO_LARGE);
            }
            if *revision != preview.revision {
                return Err(StatusCode::CONFLICT);
            }
            drop(view);
            let changed = state
                .collab_hub
                .edit_doc_markdown(*doc, uid, &state.db, &state.inner, |current| {
                    if preview.expires <= now()
                        || current.revision != *revision
                        || current.markdown != preview.text
                    {
                        return Err(());
                    }
                    Ok(body.clone())
                })
                .await
                .map_err(|_| StatusCode::CONFLICT)?;
            crate::designs::sync_doc_markdown_design_refs(state, *doc, &changed.markdown);
            let guard = state.inner.read().await;
            let preview = record
                .preview(&actor, &guard.snapshot, now(), *doc)
                .map_err(fault)?;
            Ok(json!({"preview":preview}))
        }
        Operation::Comment { .. } | Operation::Propose { .. } => {
            drop(view);
            let mut store = state.inner.write().await;
            if owner(&store.snapshot, workspace)
                .map(|o| o.to_string())
                .as_ref()
                != Some(&record.owner)
            {
                return Err(DENIED);
            }
            let cid = store.alloc_id();
            let id = record
                .apply_change(&actor, &mut store.snapshot, now(), &op, cid)
                .map_err(fault)?;
            let preview = record
                .preview(&actor, &store.snapshot, now(), id)
                .map_err(fault)?;
            drop(store);
            state.persist().await;
            Ok(json!({"preview":preview}))
        }
        _ => {
            let previous = record.generation;
            let delete = record.update(&actor, &op, Some(s), now()).map_err(fault)?;
            save(state, &record, previous, delete)?;
            listing(state, uid)
        }
    }
}

async fn command(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(op): Json<Operation>,
) -> Response {
    let method = if op.read_only() { "GET" } else { "POST" };
    let uid = match verified_credential(&state, &headers, method) {
        Ok(Some(ctx)) => ctx.user.id,
        Ok(None) => return StatusCode::UNAUTHORIZED.into_response(),
        Err(resp) => return resp,
    };
    let result = match perform(&state, uid, op).await {
        Ok(value) => Json(value).into_response(),
        Err(status) => (status, Json(json!({"error":status.as_u16()}))).into_response(),
    };
    ([(header::CACHE_CONTROL, "private, no-store")], result).into_response()
}
