use super::*;
use openlark_core::{cloud_changes::Delta, discovery};

pub async fn load(a: &Storage, space: Space) -> Result<(u64, Option<WorkspaceSnapshot>)> {
    let Some((rev, body)) = a.db.read(space).await? else {
        return Ok((0, None));
    };
    let clear = a
        .vault
        .open(&format!("workspace/{}/{rev}", hex::encode(space)), &body)?;
    Ok((
        rev,
        Some(serde_json::from_slice(&clear).map_err(|_| Error::Data)?),
    ))
}
pub async fn save(
    a: &Storage,
    space: Space,
    revision: u64,
    snapshot: WorkspaceSnapshot,
    link: Option<Vec<u8>>,
) -> Result<Json<Value>> {
    let rev = revision.checked_add(1).ok_or(Error::BadInput)?;
    let clear = serde_json::to_vec(&snapshot).map_err(|_| Error::Data)?;
    if clear.len() > 64 * 1024 * 1024 {
        return Err(Error::TooLarge);
    }
    let live = snapshot
        .docs
        .iter()
        .filter(|d| !d.trashed && d.kind != "folder")
        .map(|d| d.id)
        .collect();
    let body = a
        .vault
        .seal(&format!("workspace/{}/{rev}", hex::encode(space)), &clear)?;
    let used = a.db.write(space, revision, body, live, link).await?;
    Ok(Json(
        json!({"revision":rev,"used":used,"limit":db::FREE_BYTES}),
    ))
}
pub async fn patch(
    State(a): State<Arc<Storage>>,
    h: HeaderMap,
    body: Bytes,
) -> Result<Json<Value>> {
    let space = identity(&a.ticket_key, &h)?;
    let delta: Delta = serde_json::from_slice(&body).map_err(|_| Error::BadInput)?;
    let (rev, old) = load(&a, space).await?;
    if rev != delta.revision {
        return Err(Error::Conflict);
    }
    let next = delta
        .apply(old.ok_or(Error::Conflict)?)
        .ok_or(Error::BadInput)?;
    save(&a, space, rev, next, None).await
}
#[derive(Deserialize)]
#[serde(tag = "action", rename_all = "camelCase", deny_unknown_fields)]
enum Command {
    Agent { request: Value },
    Teams { request: Box<teams::Operation> },
    Delivery { request: Box<delivery::Operation> },
    Search {
        query: String,
    },
    ReferenceImpact { ids: Vec<u64>, revision: u64 },
    Preview {
        id: u64,
    },
    Flags {
        ids: Vec<u64>,
        flag: String,
        value: bool,
        revision: u64,
    },
    Share {
        id: u64,
        editable: bool,
        days: u64,
        password: String,
        revision: u64,
    },
    Revoke {
        id: u64,
    },
    Status {
        id: u64,
        known: Option<String>,
    },
}
pub async fn command(
    State(a): State<Arc<Storage>>,
    h: HeaderMap,
    body: Bytes,
) -> Result<Json<Value>> {
    let space = identity(&a.ticket_key, &h)?;
    if body.len() > 256 * 1024 {
        return Err(Error::BadInput);
    }
    let cmd: Command = serde_json::from_slice(&body).map_err(|_| Error::BadInput)?;
    if let Command::Delivery { request } = cmd {
        return delivery::owner(a, space, *request).await;
    }
    if body.len() > 65536 {
        return Err(Error::BadInput);
    }
    if let Command::Agent { request } = cmd {
        return agents::owner(a, space, request).await;
    }
    if let Command::Teams { request } = cmd {
        return teams::command(a, space, *request).await;
    }
    if let Command::Revoke { id } = cmd {
        return links::revoke(&a, space, id).await;
    }
    if let Command::Status { id, known } = cmd {
        return links::status(&a, space, id, known.as_deref()).await;
    }
    let (rev, snapshot) = load(&a, space).await?;
    let Some(mut s) = snapshot else {
        if matches!(cmd, Command::Search { .. }) {
            return Ok(Json(json!({"hits":[],"revision":0})));
        }
        return Err(Error::Missing);
    };
    match cmd {
        Command::Search { query } => {
            let results = discovery::search(&s, &query, false, 150);
            Ok(Json(json!({"hits":results,"revision":rev})))
        }
        Command::ReferenceImpact { ids, revision } => {
            if rev != revision {
                return Err(Error::Conflict);
            }
            if ids.is_empty() || ids.len() > 1000 {
                return Err(Error::BadInput);
            }
            let impacts = openlark_core::references::impacts(&s, &ids, None)
                .map_err(|_| Error::BadInput)?;
            Ok(Json(json!({"impacts": impacts, "revision": rev})))
        }
        Command::Preview { id } => {
            if !s.docs.iter().any(|d| d.id == id && !d.trashed) {
                return Err(Error::Missing);
            }
            let text = s
                .doc_contents
                .iter()
                .find(|c| c.doc_id == id)
                .map(|c| c.markdown.chars().take(1500).collect::<String>());
            Ok(Json(json!({"text":text,"revision":rev})))
        }
        Command::Flags {
            ids,
            flag,
            value,
            revision,
        } => {
            if revision != rev {
                return Err(Error::Conflict);
            }
            if ids.is_empty() || ids.len() > 1000 {
                return Err(Error::BadInput);
            }
            let now = chrono::Utc::now().to_rfc3339();
            for d in &mut s.docs {
                if !ids.contains(&d.id) {
                    continue;
                }
                match flag.as_str() {
                    "pinned" => d.pinned = value,
                    "starred" => d.starred = value,
                    "trashed" => {
                        d.trashed = value;
                        d.deleted_at = value.then(|| now.clone());
                        if value {
                            d.pinned = false
                        }
                    }
                    _ => return Err(Error::BadInput),
                }
            }
            let docs = json!(s.docs);
            let mut result = save(&a, space, rev, s, None).await?;
            result.0["docs"] = docs;
            Ok(result)
        }
        Command::Share {
            id,
            editable,
            days,
            password,
            revision,
        } => {
            if revision != rev {
                return Err(Error::Conflict);
            }
            let doc = s
                .docs
                .iter()
                .find(|d| d.id == id && !d.trashed && d.kind != "folder")
                .ok_or(Error::Missing)?;
            if editable && doc.kind != "doc" {
                return Err(Error::BadInput);
            }
            links::create(&a, space, id, revision, editable, days, password).await
        }
        _ => Err(Error::BadInput),
    }
}
