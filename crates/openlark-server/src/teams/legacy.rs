//! The original self-hosted document surface operates on a single shared
//! snapshot. Once the owner opts into folder ACLs, do not fall through to
//! unscoped legacy search, AI, download or write routes. The protection
//! marker survives removal of the last invitation.
use super::*;
use axum::{
    extract::{MatchedPath, Request},
    middleware::Next,
};

fn protected(state: &AppState) -> Result<BTreeSet<u64>, String> {
    state.db.with_conn(|c| {
        let mut q = c
            .prepare("SELECT value FROM kv_meta WHERE key GLOB 'team:protected:*'")
            .map_err(|e| e.to_string())?;
        let rows = q
            .query_map([], |r| r.get::<_, String>(0))
            .map_err(|e| e.to_string())?;
        rows.map(|row| {
            row.map_err(|e| e.to_string())?
                .parse()
                .map_err(|_| "Invalid project ID".into())
        })
        .collect()
    })
}

pub(crate) async fn guard(
    State(state): State<AppState>,
    path: MatchedPath,
    req: Request,
    next: Next,
) -> Response {
    let route = path.as_str();
    let family = route
        .strip_prefix("/api/")
        .unwrap_or_default()
        .split('/')
        .next()
        .unwrap_or_default();
    if !matches!(
        family,
        "snapshot"
            | "docs"
            | "recent"
            | "favorites"
            | "pins"
            | "trash"
            | "search"
            | "files"
            | "ai"
            | "mcp"
            | "sync"
            | "sheets"
            | "bases"
            | "slides"
            | "boards"
            | "noema"
            | "synced-blocks"
            | "wiki"
            | "org"
            | "workspaces"
    ) || (route == "/api/mcp" && crate::mcp::agent_bearer(req.headers()).is_some())
    {
        return next.run(req).await;
    }
    let ids = match protected(&state) {
        Ok(ids) if ids.is_empty() => return next.run(req).await,
        Ok(ids) => ids,
        Err(_) => return STORAGE.into_response(),
    };
    let ctx = match verified_credential(&state, req.headers(), req.method().as_str()) {
        Ok(Some(ctx)) => ctx,
        Ok(None) => return StatusCode::UNAUTHORIZED.into_response(),
        Err(e) => return e,
    };
    let uid = ctx.user.id;
    let data = state.inner.read().await;
    let s = &data.snapshot;
    if ids.iter().all(|id| owner(s, *id).is_none_or(|o| o == uid)) {
        drop(data);
        return next.run(req).await;
    }
    // A server-side, per-account snapshot. Shared notes require /api/teams:
    // copying them into the caller's workspace would bypass the offline lease.
    if matches!(req.method().as_str(), "GET" | "HEAD") {
        let mut scoped = openlark_core::hosted::workspace(
            None,
            ctx.user.name.clone(),
            ctx.user.created_at.clone(),
        );
        scoped.user = ctx.user;
        scoped.workspaces = s
            .workspaces
            .iter()
            .filter(|w| w.owner_id == uid)
            .cloned()
            .collect();
        let own: BTreeSet<_> = scoped.workspaces.iter().map(|w| w.id).collect();
        scoped.docs = s
            .docs
            .iter()
            .filter(|d| own.contains(&d.workspace_id))
            .cloned()
            .collect();
        let docs: BTreeSet<_> = scoped.docs.iter().map(|d| d.id).collect();
        macro_rules! copy {
            ($field:ident) => {
                scoped.$field = s
                    .$field
                    .iter()
                    .filter(|e| docs.contains(&e.doc_id))
                    .cloned()
                    .collect();
            };
        }
        copy!(doc_contents);
        copy!(boards);
        copy!(sheets);
        copy!(slides);
        copy!(bases);
        copy!(attachments);
        let out = match route {
            "/api/snapshot" => json!(scoped),
            "/api/docs" | "/api/recent" | "/api/favorites" | "/api/pins" | "/api/trash"
            | "/api/search" => {
                let term = req
                    .uri()
                    .query()
                    .unwrap_or("")
                    .split('&')
                    .find_map(|part| part.strip_prefix("q="))
                    .unwrap_or("");
                let query = urlencoding::decode(term).unwrap_or_default().to_lowercase();
                scoped.docs.retain(|d| {
                    if route == "/api/trash" {
                        return d.trashed;
                    }
                    if d.trashed {
                        return false;
                    }
                    match route {
                        "/api/pins" => d.pinned,
                        "/api/favorites" => d.starred,
                        "/api/search" => {
                            query.is_empty()
                                || d.title.to_lowercase().contains(&query)
                                || scoped.doc_contents.iter().any(|c| {
                                    c.doc_id == d.id && c.markdown.to_lowercase().contains(&query)
                                })
                        }
                        _ => true,
                    }
                });
                json!({"docs":scoped.docs,"attachments":[],"designs":[]})
            }
            "/api/docs/{id}" | "/api/docs/{id}/content" => {
                let id = req
                    .uri()
                    .path()
                    .split('/')
                    .nth(3)
                    .and_then(|n| n.parse::<u64>().ok())
                    .unwrap_or(0);
                if !docs.contains(&id) {
                    return DENIED.into_response();
                }
                drop(data);
                return next.run(req).await;
            }
            _ => return DENIED.into_response(),
        };
        return ([(header::CACHE_CONTROL, "private, no-store")], Json(out)).into_response();
    }
    DENIED.into_response()
}
