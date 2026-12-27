//! Authenticated multi-document deliveries. Each audience gets an independent
//! capability. The encrypted review copy is never taken from the live workspace
//! on a guest read. All mutations serialize against the owner's quota row.
use super::*;
use db::{db_error, file_usage, lock_usage};
use mysql::{prelude::Queryable, Transaction, TxOpts};
use openlark_core::delivery::{
    Anchor, Decision, Edition, Fault, Feedback, File, Listing, Publication, Record,
};
use sha2::Digest;
use uuid::Uuid;

mod guest;
pub(super) use guest::{guest, GuestEnvelope};

impl From<Fault> for Error {
    fn from(value: Fault) -> Self {
        match value {
            Fault::Changed => Error::Conflict,
            Fault::Missing => Error::Missing,
            Fault::Denied => Error::Unauthorized,
            Fault::Invalid => Error::BadInput,
            Fault::Full => Error::TooLarge,
        }
    }
}

#[derive(Deserialize)]
#[serde(tag = "op", rename_all = "camelCase", deny_unknown_fields)]
pub(super) enum Operation {
    List,
    Files,
    Inspect {
        id: Uuid,
    },
    Publish {
        id: Option<Uuid>,
        client: String,
        expected: u32,
        days: u64,
        downloads: bool,
        history: bool,
        content: Publication,
    },
    Resolve {
        id: Uuid,
        event: Uuid,
    },
    Revoke {
        id: Uuid,
    },
    Clear {
        id: Uuid,
    },
}

fn label(space: Space, id: Uuid) -> String {
    format!("delivery/{}/{}", hex::encode(space), id.simple())
}
fn token(a: &Storage, space: Space, id: Uuid) -> String {
    let message = label(space, id);
    hex::encode(mac(&a.ticket_key, &message).finalize().into_bytes())
}

fn expiry(days: u64) -> Result<u64> {
    match days {
        1 | 7 | 30 => Ok(now() + days * 86_400),
        _ => Err(Error::BadInput),
    }
}

fn list_entry(r: &Record, id: Uuid, expires: u64, visits: u64) -> Result<Listing> {
    Ok(Listing {
        id: id.to_string(),
        client: r.client.clone(),
        version: r.version(),
        title: r.editions.last().ok_or(Error::Data)?.content.title.clone(),
        downloads: r.downloads,
        revoked: r.revoked,
        expires,
        visits,
        pending: r.feedback.iter().filter(|f| !f.resolved).count(),
    })
}

struct Locked {
    space: Space,
    id: Uuid,
    record: Record,
    expires: u64,
    visits: u64,
    size: u64,
}
impl Locked {
    fn get(a: &Storage, tx: &mut Transaction<'_>, space: Space, id: Uuid) -> Result<Self> {
        let (body,expires,visits,size):(Vec<u8>,u64,u64,u64)=tx.exec_first(
            "SELECT sealed_body,expires,visits,body_size FROM ol_web_deliveries WHERE space_id=? AND delivery_id=? FOR UPDATE",
            (&space[..],id.as_bytes().as_slice())).map_err(db_error)?.ok_or(Error::Missing)?;
        let data = a.vault.open(&label(space, id), &body)?;
        let record = serde_json::from_slice(&data).map_err(|_| Error::Data)?;
        Ok(Self {
            space,
            id,
            record,
            expires,
            visits,
            size,
        })
    }

    fn listing(&self) -> Result<Listing> {
        list_entry(&self.record, self.id, self.expires, self.visits)
    }

    fn owner_payload(&self, a: &Storage) -> Result<Json<Value>> {
        let live = self.record.revoked.is_none() && self.expires > now();
        let token = live.then(|| token(a, self.space, self.id));
        Ok(Json(
            json!({"entry":self.listing()?,"record":self.record,"token":token}),
        ))
    }

    fn persist(&self, a: &Storage, tx: &mut Transaction<'_>, snapshot: u64) -> Result<()> {
        let clear = serde_json::to_vec(&self.record).map_err(|_| Error::Data)?;
        if clear.len() > 2 * 1024 * 1024 {
            return Err(Error::TooLarge);
        }
        let size = clear.len() as u64;
        let space = self.space;
        let id = self.id;
        let scope = label(space, id);
        let body = a.vault.seal(&scope, &clear)?;
        let summary = a.vault.seal(
            &format!("{scope}/list"),
            &serde_json::to_vec(&self.listing()?).map_err(|_| Error::Data)?,
        )?;
        // Enforce the same quota for new releases and pending feedback as for
        // ordinary documents. Revoking access must remain possible when full.
        if self.record.revoked.is_none() {
            db::check_quota(
                snapshot.saturating_add(file_usage(tx, space)?),
                self.size,
                size,
            )?;
        }
        if self.size == 0 {
            let digest = Sha256::digest(token(a, space, id).as_bytes());
            tx.exec_drop("INSERT INTO ol_web_deliveries (space_id,delivery_id,digest,expires,sealed_summary,sealed_body,body_size) VALUES (?,?,?,?,?,?,?)",
                 (&space[..],id.as_bytes().as_slice(),&digest[..],self.expires,summary,body,size)).map_err(db_error)?;
        } else {
            tx.exec_drop("UPDATE ol_web_deliveries SET expires=?,sealed_summary=?,sealed_body=?,body_size=? WHERE space_id=? AND delivery_id=?",
                 (self.expires,summary,body,size,&space[..],id.as_bytes().as_slice())).map_err(db_error)?;
        }
        Ok(())
    }
}

fn check_attachments(
    tx: &mut Transaction<'_>,
    a: &Storage,
    space: Space,
    requested: &[File],
) -> Result<Vec<File>> {
    if requested.len() > 20 {
        return Err(Error::BadInput);
    }
    let mut actual = Vec::new();
    for file in requested {
        let id = Uuid::parse_str(&file.id).map_err(|_| Error::BadInput)?;
        let (sealed,size):(Vec<u8>,u64)=tx.exec_first("SELECT sealed_name,byte_size FROM ol_web_files WHERE space_id=? AND file_id=? FOR UPDATE",
            (&space[..],id.as_bytes().as_slice())).map_err(db_error)?.ok_or(Error::Missing)?;
        let clear = a
            .vault
            .open(&format!("name/{}", files::object(&space, id)), &sealed)?;
        let name = String::from_utf8(clear).map_err(|_| Error::Data)?;
        actual.push(File {
            id: id.to_string(),
            size,
            name,
        });
    }
    Ok(actual)
}

pub(super) async fn owner(
    a: Arc<Storage>,
    space: Space,
    request: Operation,
) -> Result<Json<Value>> {
    if matches!(request, Operation::Files) {
        let mut files = Vec::new();
        for (bytes, sealed, size) in a.db.files(space).await? {
            let id = Uuid::from_slice(&bytes).map_err(|_| Error::Data)?;
            let name = a
                .vault
                .open(&format!("name/{}", files::object(&space, id)), &sealed)?;
            files.push(File {
                id: id.to_string(),
                name: String::from_utf8(name).map_err(|_| Error::Data)?,
                size,
            });
        }
        return Ok(Json(json!({"files":files})));
    }
    let _permit = a.transfers.try_acquire().map_err(|_| Error::Busy)?;
    let saved = if matches!(request, Operation::Publish { .. }) {
        Some(workspace::load(&a, space).await?)
    } else {
        None
    };
    let db = a.db.clone();
    let a = a.clone();
    db.run(move|c|{
        if matches!(request,Operation::List){
            let rows:Vec<(Vec<u8>,Vec<u8>,u64)>=c.exec("SELECT delivery_id,sealed_summary,visits FROM ol_web_deliveries WHERE space_id=? ORDER BY updated_at DESC",(&space[..],)).map_err(db_error)?;
            let mut result=Vec::new();
            for (id,bytes,visits) in rows {
                let id=Uuid::from_slice(&id).map_err(|_|Error::Data)?;
                let clear=a.vault.open(&format!("{}/list",label(space,id)),&bytes)?;
                let mut value:Listing=serde_json::from_slice(&clear).map_err(|_|Error::Data)?;
                value.visits=visits;
                result.push(value);
            }
            return Ok(Json(json!({"entries":result})))
        }
        let mut tx=c.start_transaction(TxOpts::default()).map_err(db_error)?;
        let (revision,bytes)=lock_usage(&mut tx,space)?;
        let current=match request {
            Operation::Inspect{id}=>return Locked::get(&a,&mut tx,space,id)?.owner_payload(&a),
            Operation::Publish{id,client,expected,days,downloads,history,content}=>{
                let (loaded,source)=saved.ok_or(Error::Data)?;
                if loaded!=revision{return Err(Error::Conflict)}
                let matched=check_attachments(&mut tx,&a,space,&content.files)?;
                content.validate(&source.ok_or(Error::Missing)?,&matched)?;
                let expires=expiry(days)?;
                let mut locked=if let Some(id)=id{
                    let old=Locked::get(&a,&mut tx,space,id)?;
                    // Releasing to a different recipient requires a fresh grant.
                    if client!=old.record.client || old.expires<=now(){return Err(Error::Conflict)}
                    old
                }else{
                    let count:u64=tx.exec_first("SELECT COUNT(*) FROM ol_web_deliveries WHERE space_id=?",(&space[..],)).map_err(db_error)?.ok_or(Error::Storage)?;
                    if count>=500{return Err(Error::Quota)}
                    Locked{space,id:Uuid::new_v4(),record:Record::new(client)?,expires,visits:0,size:0}
                };
                locked.record.publish(expected,content,now(),history,downloads)?;
                locked.expires=expires;
                locked
            }
            Operation::Resolve{id,event}=>{
                let mut locked=Locked::get(&a,&mut tx,space,id)?;
                let item=locked.record.feedback.iter_mut().find(|f|f.id==event.to_string()).ok_or(Error::Missing)?;
                item.resolved=true;
                locked
            }
            Operation::Revoke{id}=>{
                let mut locked=Locked::get(&a,&mut tx,space,id)?;
                locked.record.revoke(now());
                locked.expires=0;
                locked
            }
            Operation::Clear{id}=>{
                // Explicit owner-only archive deletion after revocation frees
                // quota. Preserve the encrypted audit summary and revoke date.
                let mut locked=Locked::get(&a,&mut tx,space,id)?;
                if locked.record.revoked.is_none(){return Err(Error::Conflict)}
                locked.record.feedback.clear();
                let last=locked.record.editions.pop().ok_or(Error::Data)?;
                locked.record.editions=vec![Edition{
                    content:Publication{title:last.content.title,..Default::default()},..last
                }];
                locked
            }
            _=>return Err(Error::BadInput)
        };
        current.persist(&a,&mut tx,bytes)?;
        tx.commit().map_err(db_error)?;
        current.owner_payload(&a)
    }).await
}

#[cfg(test)]
mod mysql_test;
