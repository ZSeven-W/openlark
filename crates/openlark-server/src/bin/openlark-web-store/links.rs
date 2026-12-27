//! Hosted share capabilities. The raw token is returned once; the viewer sends
//! it in a POST body, never in a request path, query, or referrer.
use super::*;
use db::{db_error, lock_usage};
use mysql::prelude::Queryable;
use sha2::Digest;

fn digest(token: &str) -> Vec<u8> {
    Sha256::digest(token.as_bytes()).to_vec()
}

pub async fn create(
    a: &Storage,
    space: Space,
    id: u64,
    revision: u64,
    editable: bool,
    days: u64,
    password: String,
) -> Result<Json<Value>> {
    if !matches!(days, 1 | 7 | 30)
        || (!password.is_empty() && !(6..=128).contains(&password.trim().chars().count()))
    {
        return Err(Error::BadInput);
    }
    let token = hex::encode(rand::random::<Space>());
    let key = digest(&token);
    let pass = (!password.is_empty()).then(|| {
        mac(&a.ticket_key, &format!("link/{token}/{password}"))
            .finalize()
            .into_bytes()
            .to_vec()
    });
    let expires = now() + days * 86400;
    a.db.run(move|c|{
        let mut tx=c.start_transaction(mysql::TxOpts::default()).map_err(db_error)?;
        if lock_usage(&mut tx,space)?.0!=revision{return Err(Error::Conflict)}
        tx.exec_drop("DELETE FROM ol_web_links WHERE space_id=? AND doc_id=?",(&space[..],id)).map_err(db_error)?;
        tx.exec_drop("INSERT INTO ol_web_links(space_id,doc_id,digest,editable,expires,pass_hash) VALUES (?,?,?,?,?,?)",(&space[..],id,key,editable,expires,pass)).map_err(db_error)?;
        tx.commit().map_err(db_error)
    }).await?;
    Ok(Json(
        json!({"token":token,"expires":expires,"editable":editable}),
    ))
}
pub async fn revoke(a: &Storage, space: Space, id: u64) -> Result<Json<Value>> {
    a.db.run(move |c| {
        c.exec_drop(
            "DELETE FROM ol_web_links WHERE space_id=? AND doc_id=?",
            (&space[..], id),
        )
        .map_err(db_error)
    })
    .await?;
    Ok(Json(json!({"revoked":true})))
}
pub async fn status(
    a: &Storage,
    space: Space,
    id: u64,
    known: Option<&str>,
) -> Result<Json<Value>> {
    let current:Option<(u64,bool,bool,Vec<u8>)>=a.db.run(move|c|c.exec_first("SELECT expires,editable,pass_hash IS NOT NULL,digest FROM ol_web_links WHERE space_id=? AND doc_id=? AND expires>UNIX_TIMESTAMP()",(&space[..],id)).map_err(db_error)).await?;
    Ok(Json(match current {
        Some((expires, editable, protected, key)) => {
            json!({"active":true,"matches":known.is_some_and(|token| digest(token)==key),"expires":expires,"editable":editable,"protected":protected})
        }
        None => json!({"active":false}),
    }))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Request {
    token: String,
    #[serde(default)]
    password: String,
    version: Option<String>,
    text: Option<String>,
}
type Grant = (Vec<u8>, u64, bool, Option<Vec<u8>>, u64);
async fn authorize(a: &Storage, r: &Request) -> Result<(Space, u64, bool)> {
    if r.token.len() != 64
        || !r.token.bytes().all(|x| x.is_ascii_hexdigit())
        || r.password.len() > 512
    {
        return Err(Error::BadInput);
    }
    let key = digest(&r.token);
    let verifier = mac(&a.ticket_key, &format!("link/{}/{}", r.token, r.password));
    let supplied = !r.password.is_empty();
    a.db.run(move|c|{
        let mut tx=c.start_transaction(mysql::TxOpts::default()).map_err(db_error)?;
        let (space,doc,edit,pass,retry):Grant=tx.exec_first("SELECT space_id,doc_id,editable,pass_hash,retry_after FROM ol_web_links WHERE digest=? AND expires>UNIX_TIMESTAMP() FOR UPDATE",(&key,)).map_err(db_error)?.ok_or(Error::Missing)?;
        if let Some(hash)=pass{
            if retry>now(){return Err(Error::Busy)}
            if !supplied{return Err(Error::Unauthorized)}
            if verifier.verify_slice(&hash).is_err(){
                tx.exec_drop("UPDATE ol_web_links SET retry_after=IF(failures>=4,UNIX_TIMESTAMP()+60,0), failures=MOD(failures+1,5) WHERE digest=?",(&key,)).map_err(db_error)?;
                tx.commit().map_err(db_error)?;
                return Err(Error::Unauthorized)
            }
            tx.exec_drop("UPDATE ol_web_links SET failures=0,retry_after=0 WHERE digest=?",(&key,)).map_err(db_error)?;
        }
        tx.commit().map_err(db_error)?;
        Ok((space.try_into().map_err(|_|Error::Data)?,doc,edit))
    }).await
}

// Explicit projections: no layout state, account profile, comments, prompts,
// other documents or cloud attachment URLs are included.
fn content(s: &WorkspaceSnapshot, id: u64, kind: &str) -> Option<String> {
    Some(match kind {
        "doc" => s
            .doc_contents
            .iter()
            .find(|d| d.doc_id == id)?
            .markdown
            .clone(),
        "sheet" => s
            .sheets
            .iter()
            .find(|d| d.doc_id == id)?
            .sheets
            .iter()
            .map(|ws| {
                format!(
                    "{}\n{}",
                    ws.title,
                    ws.cells
                        .iter()
                        .map(|c| format!("{}   {}", c.a1, c.computed))
                        .collect::<Vec<_>>()
                        .join("\n")
                )
            })
            .collect::<Vec<_>>()
            .join("\n\n"),
        "base" => s
            .bases
            .iter()
            .find(|d| d.doc_id == id)?
            .records
            .iter()
            .map(|r| format!("{} · {} · {}%", r.title, r.status.label(), r.progress))
            .collect::<Vec<_>>()
            .join("\n"),
        "slides" => s
            .slides
            .iter()
            .find(|d| d.doc_id == id)?
            .pages
            .iter()
            .map(|p| format!("{}\n{}\n{}", p.title, p.subtitle, p.bullets.join("\n")))
            .collect::<Vec<_>>()
            .join("\n\n"),
        "board" => s
            .boards
            .iter()
            .find(|d| d.doc_id == id)?
            .nodes
            .iter()
            .map(|n| n.label.clone())
            .collect::<Vec<_>>()
            .join("\n"),
        _ => return None,
    })
}
fn version(text: &str) -> String {
    hex::encode(Sha256::digest(text.as_bytes()))
}
#[derive(Deserialize)]
#[serde(untagged)]
enum Access {
    Link(Request),
    Delivery(delivery::GuestEnvelope),
}

pub async fn access(State(a): State<Arc<Storage>>, body: Bytes) -> Result<Response> {
    let response = match serde_json::from_slice(&body).map_err(|_| Error::BadInput)? {
        Access::Link(request) => single(a, request).await?.into_response(),
        Access::Delivery(envelope) => delivery::guest(a, envelope).await?,
    };
    Ok(([("cache-control", "private, no-store"), ("referrer-policy", "no-referrer"),
          ("x-content-type-options", "nosniff")], response).into_response())
}

async fn single(a: Arc<Storage>, request: Request) -> Result<Json<Value>> {
    let (space, id, editable) = authorize(&a, &request).await?;
    let _permit = a.transfers.try_acquire().map_err(|_| Error::Busy)?;
    let (rev, s) = workspace::load(&a, space).await?;
    let mut s = s.ok_or(Error::Missing)?;
    let d = s
        .docs
        .iter()
        .find(|d| d.id == id && !d.trashed)
        .ok_or(Error::Missing)?;
    let old = content(&s, id, &d.kind).ok_or(Error::Missing)?;
    let allowed = editable && d.kind == "doc";
    if let Some(text) = request.text {
        if !allowed {
            return Err(Error::Unauthorized);
        }
        if request.version != Some(version(&old)) {
            return Err(Error::Conflict);
        }
        let doc = s
            .doc_contents
            .iter_mut()
            .find(|d| d.doc_id == id)
            .ok_or(Error::Missing)?;
        let current = version(&text);
        doc.markdown = text;
        doc.revision = doc.revision.saturating_add(1);
        if let Some(meta) = s.docs.iter_mut().find(|d| d.id == id) {
            meta.updated_at = chrono::Utc::now().to_rfc3339()
        }
        let _ = workspace::save(&a, space, rev, s, Some(digest(&request.token))).await?;
        return Ok(Json(json!({"version":current})));
    }
    Ok(Json(
        json!({"title":d.title,"text":old,"editable":allowed,"version":version(&old)}),
    ))
}
#[test]
fn projection_excludes_other_documents_and_account() {
    let s = openlark_core::seed::default_snapshot();
    let d = &s.doc_contents[0];
    assert_eq!(content(&s, d.doc_id, "doc").unwrap(), d.markdown);
    assert!(content(&s, d.doc_id, "sheet").is_none());
    assert!(content(&s, u64::MAX, "doc").is_none());
}
