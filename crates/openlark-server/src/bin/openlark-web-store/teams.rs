//! Authenticated project invitations and delegated folder access.
//! An account is the issuer-verified 32-byte space, never a supplied profile.
use super::*;
use db::db_error;
use mysql::prelude::Queryable;
pub(super) use openlark_core::hub::teams::Operation;
use openlark_core::hub::teams::{self as domain, Listing, Membership};
use uuid::Uuid;

impl From<domain::Error> for Error {
    fn from(err: domain::Error) -> Self {
        match err {
            domain::Error::Forbidden => Self::Unauthorized,
            domain::Error::Conflict => Self::Conflict,
            domain::Error::Invalid => Self::BadInput,
            domain::Error::TooLarge => Self::TooLarge,
        }
    }
}

pub(super) struct WriteGuard {
    id: String,
    generation: u64,
    member: Space,
    expires: i64,
}

impl WriteGuard {
    /// Checked under the same row locks and revision as the workspace save.
    pub(super) fn validate(&self, tx: &mut mysql::Transaction<'_>, owner: Space) -> Result<()> {
        let row:Option<u8>=tx.exec_first(
            "SELECT 1 FROM ol_web_team_memberships WHERE id=? AND generation=? AND owner_id=? AND member_id=? AND UNIX_TIMESTAMP() < ? FOR UPDATE",
            (&self.id,self.generation,&owner[..],&self.member[..],self.expires)
        ).map_err(db_error)?;
        row.map(|_| ()).ok_or(Error::Unauthorized)
    }
}

type Row = (String, u64, Vec<u8>);

fn context(id: &str, generation: u64) -> String {
    format!("team/v1/{id}/{generation}")
}
fn decode(a: &Storage, (id, generation, sealed): Row) -> Result<Membership> {
    let raw = a.vault.open(&context(&id, generation), &sealed)?;
    let record: Membership = serde_json::from_slice(&raw).map_err(|_| Error::Data)?;
    if record.id != id || record.generation != generation {
        return Err(Error::Data);
    }
    Ok(record)
}
fn encode(a: &Storage, m: &Membership) -> Result<Vec<u8>> {
    let raw = serde_json::to_vec(m).map_err(|_| Error::Data)?;
    a.vault.seal(&context(&m.id, m.generation), &raw)
}

async fn listing(a: &Storage, actor: Space) -> Result<Json<Value>> {
    let account = hex::encode(actor);
    let rows:Vec<Row>=a.db.run(move|c|{
        // A newly registered invitee might not have created a document yet.
        c.exec_drop(
            "INSERT INTO ol_web_spaces(space_id,revision,sealed_snapshot) VALUES (?,0,X'') ON DUPLICATE KEY UPDATE revision=revision",
            (&actor[..],),
        ).map_err(db_error)?;
        c.exec(
            "SELECT id,generation,sealed_record FROM ol_web_team_memberships WHERE owner_id=? OR member_id=? ORDER BY updated_at DESC LIMIT 256",
            (&actor[..],&actor[..])
        ).map_err(db_error)
    }).await?;
    let mut memberships = vec![];
    for row in rows {
        if let Some(m) = decode(a, row)?.visible_for(&account, now() as i64) {
            memberships.push(m)
        }
    }
    Ok(Json(json!(Listing {
        account,
        memberships
    })))
}

async fn fetch(a: &Storage, actor: Space, op: &Operation) -> Result<Membership> {
    let (id, _) = op.target().ok_or(Error::BadInput)?;
    let uid = Uuid::parse_str(id)
        .map_err(|_| Error::BadInput)?
        .to_string();
    let row:Row=a.db.run(move|c|c.exec_first(
        "SELECT id,generation,sealed_record FROM ol_web_team_memberships WHERE id=? AND (owner_id=? OR member_id=?)",
        (uid,&actor[..],&actor[..])
    ).map_err(db_error)?.ok_or(Error::Unauthorized)).await?;
    let record = decode(a, row)?;
    record.check(&hex::encode(actor), op)?;
    Ok(record)
}

async fn insert(a: &Storage, m: &Membership) -> Result<()> {
    let owner = secret(&m.owner)?;
    let member = secret(&m.member)?;
    let workspace = m.workspace;
    let id = m.id.clone();
    let payload = encode(a, m)?;
    a.db.run(move|c|{
        let mut tx=c.start_transaction(mysql::TxOpts::default()).map_err(db_error)?;
        db::lock_usage(&mut tx,owner)?;
        let known:Option<u8>=tx.exec_first("SELECT 1 FROM ol_web_spaces WHERE space_id=?",(&member[..],)).map_err(db_error)?;
        if known.is_none() {return Err(Error::Missing)}
        let count:u64=tx.exec_first("SELECT COUNT(*) FROM ol_web_team_memberships WHERE owner_id=?",(&owner[..],)).map_err(db_error)?.ok_or(Error::Storage)?;
        if count>=128 {return Err(Error::TooLarge)}
        tx.exec_drop(
            "INSERT INTO ol_web_team_memberships (id,owner_id,member_id,workspace,generation,sealed_record) VALUES (?,?,?,?,1,?)",
            (id,&owner[..],&member[..],workspace,payload)
        ).map_err(db_error)?;
        tx.commit().map_err(db_error)
    }).await
}

async fn update(a: &Storage, m: &Membership, previous: u64, delete: bool) -> Result<()> {
    let id = m.id.clone();
    let generation = m.generation;
    let payload = encode(a, m)?;
    a.db.run(move|c|{
        if delete {
            c.exec_drop("DELETE FROM ol_web_team_memberships WHERE id=? AND generation=?",(id,previous)).map_err(db_error)?;
        } else {
            c.exec_drop("UPDATE ol_web_team_memberships SET generation=?,sealed_record=? WHERE id=? AND generation=?",
                (generation,payload,id,previous)).map_err(db_error)?;
        }
        if c.affected_rows()!=1 {return Err(Error::Conflict)}
        Ok(())
    }).await
}

async fn write(
    a: &Storage,
    owner: Space,
    revision: u64,
    snapshot: &WorkspaceSnapshot,
    guard: WriteGuard,
) -> Result<()> {
    let next = revision.checked_add(1).ok_or(Error::Conflict)?;
    let bytes = serde_json::to_vec(snapshot).map_err(|_| Error::Data)?;
    if bytes.len() > 64 * 1024 * 1024 {
        return Err(Error::TooLarge);
    }
    let body = a
        .vault
        .seal(&format!("workspace/{}/{next}", hex::encode(owner)), &bytes)?;
    let live = snapshot
        .docs
        .iter()
        .filter(|d| !d.trashed && d.kind != "folder")
        .map(|d| d.id)
        .collect();
    a.db.write_guarded(owner, revision, body, live, None, Some(guard))
        .await?;
    Ok(())
}

pub(super) async fn command(a: Arc<Storage>, actor: Space, op: Operation) -> Result<Json<Value>> {
    let account = hex::encode(actor);
    if matches!(op, Operation::List) {
        return listing(&a, actor).await;
    }
    if let Operation::Invite {
        workspace,
        member,
        share,
    } = &op
    {
        let recipient = secret(member.trim()).map_err(|_| Error::BadInput)?;
        let (_, s) = workspace::load(&a, actor).await?;
        let s = s.ok_or(Error::Missing)?;
        let record = Membership::invite(
            Uuid::new_v4().to_string(),
            account,
            hex::encode(recipient),
            *workspace,
            share,
            &s,
            now() as i64,
        )?;
        insert(&a, &record).await?;
        return listing(&a, actor).await;
    }
    let mut record = fetch(&a, actor, &op).await?;
    let owner = secret(&record.owner)?;
    if !matches!(
        op,
        Operation::Read { .. }
            | Operation::Browse { .. }
            | Operation::Edit { .. }
            | Operation::Comment { .. }
            | Operation::Propose { .. }
    ) {
        let previous = record.generation;
        let s = if matches!(op, Operation::Share { .. }) {
            if actor != owner {
                return Err(Error::Unauthorized);
            }
            workspace::load(&a, owner).await?.1
        } else {
            None
        };
        let delete = record.update(&account, &op, s.as_ref(), now() as i64)?;
        update(&a, &record, previous, delete).await?;
        return listing(&a, actor).await;
    }
    if !record.accepted || record.member != account {
        return Err(Error::Unauthorized);
    }
    let (rev, s) = workspace::load(&a, owner).await?;
    let mut s = s.ok_or(Error::Missing)?;
    // Re-read after loading (and before revealing any data). A revision
    // change or revocation invalidates stale requests, including previews.
    let record = fetch(&a, actor, &op).await?;
    if let Operation::Browse { query, .. } = &op {
        let entries = record.browse(&account, &s, now() as i64, query)?;
        return Ok(Json(json!({"entries":entries})));
    }
    let doc = if let Operation::Read { doc, .. } = &op {
        *doc
    } else {
        let cid = s
            .doc_contents
            .iter()
            .flat_map(|d| &d.comments)
            .map(|c| c.id)
            .max()
            .unwrap_or(0)
            .checked_add(1)
            .ok_or(Error::TooLarge)?;
        let doc = record.apply_change(&account, &mut s, now() as i64, &op, cid)?;
        let expires = record.preview(&account, &s, now() as i64, doc)?.expires;
        let guard = WriteGuard {
            id: record.id.clone(),
            generation: record.generation,
            member: actor,
            expires,
        };
        write(&a, owner, rev, &s, guard).await?;
        doc
    };
    let preview = record.preview(&account, &s, now() as i64, doc)?;
    Ok(Json(json!({"preview":preview})))
}
