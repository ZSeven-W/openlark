use super::*;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct GuestEnvelope {
    delivery: GuestRequest,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct GuestRequest {
    token: String,
    operation: AudienceAction,
}
#[derive(Deserialize)]
#[serde(tag = "op", rename_all = "camelCase", deny_unknown_fields)]
enum AudienceAction {
    View {
        version: Option<u32>,
    },
    File {
        version: u32,
        index: usize,
    },
    Review {
        version: u32,
        anchor: Anchor,
        decision: Decision,
        text: String,
    },
}

fn digest(key: &str) -> Result<Space> {
    if key.len() != 64 || !key.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err(Error::Missing);
    }
    Ok(Sha256::digest(key.as_bytes()).into())
}

fn lookup(tx: &mut Transaction<'_>, key: Space) -> Result<(Space, Uuid)> {
    let (raw,id):(Vec<u8>,Vec<u8>)=tx.exec_first(
        "SELECT space_id,delivery_id FROM ol_web_deliveries WHERE digest=? AND expires>UNIX_TIMESTAMP()",
        (&key[..],)).map_err(db_error)?.ok_or(Error::Missing)?;
    Ok((
        raw.try_into().map_err(|_| Error::Data)?,
        Uuid::from_slice(&id).map_err(|_| Error::Data)?,
    ))
}

fn verify(current: &Locked) -> Result<()> {
    if current.expires <= now() || current.record.revoked.is_some() {
        return Err(Error::Missing);
    }
    Ok(())
}

fn file_id(locked: &Locked, version: u32, index: usize) -> Result<Uuid> {
    verify(locked)?;
    Uuid::parse_str(&locked.record.file(version, index)?.id).map_err(|_| Error::Data)
}

async fn download(a: Arc<Storage>, key: Space, version: u32, index: usize) -> Result<Response> {
    let auth = a.clone();
    let (space, id, file) =
        a.db.run(move |c| {
            let mut tx = c.start_transaction(TxOpts::default()).map_err(db_error)?;
            let (space, id) = lookup(&mut tx, key)?;
            let locked = Locked::get(&auth, &mut tx, space, id)?;
            let file = file_id(&locked, version, index)?;
            tx.commit().map_err(db_error)?;
            Ok((space, id, file))
        })
        .await?;
    a.db.file_exists(space, *file.as_bytes()).await?;
    // No public or pre-signed OSS URLs. Reconfirm the grant after the
    // potentially slow transfer so a concurrent revocation also takes effect.
    let path = files::object(&space, file);
    let encrypted = a.oss.read(&path).await.map_err(files::oss_error)?;
    let bytes = a.vault.open(&path, &encrypted.to_bytes())?;
    let auth = a.clone();
    a.db.run(move |c| {
        let mut tx = c.start_transaction(TxOpts::default()).map_err(db_error)?;
        let locked = Locked::get(&auth, &mut tx, space, id)?;
        if file_id(&locked, version, index)? != file {
            return Err(Error::Missing);
        }
        let found: Option<u64> = tx
            .exec_first(
                "SELECT byte_size FROM ol_web_files WHERE space_id=? AND file_id=? FOR UPDATE",
                (&space[..], file.as_bytes().as_slice()),
            )
            .map_err(db_error)?;
        if found.is_none() {
            return Err(Error::Missing);
        }
        tx.commit().map_err(db_error)
    })
    .await?;
    Ok((
        [
            ("content-type", "application/octet-stream"),
            ("content-disposition", "attachment"),
        ],
        bytes,
    )
        .into_response())
}

pub(crate) async fn guest(a: Arc<Storage>, envelope: GuestEnvelope) -> Result<Response> {
    let _permit = a.transfers.try_acquire().map_err(|_| Error::Busy)?;
    let request = envelope.delivery;
    let key = digest(&request.token)?;
    if let AudienceAction::File { version, index } = request.operation {
        return download(a.clone(), key, version, index).await;
    }
    let db = a.db.clone();
    let a = a.clone();
    let data=db.run(move |c|{
        let mut tx=c.start_transaction(TxOpts::default()).map_err(db_error)?;
        // Locate the immutable grant outside the mutation transaction so
        // lock_usage sees the current quota after a competing writer commits.
        let (space,id)=lookup(&mut tx,key)?;
        let result=match request.operation {
            AudienceAction::View{version}=>{
                let current=Locked::get(&a,&mut tx,space,id)?;
                verify(&current)?;
                let view=current.record.guest(version.unwrap_or_else(|| current.record.version()))?;
                if version.is_none(){
                    tx.exec_drop("UPDATE ol_web_deliveries SET visits=visits+1 WHERE space_id=? AND delivery_id=?",
                        (&space[..],id.as_bytes().as_slice())).map_err(db_error)?;
                }
                view
            }
            AudienceAction::Review{version,anchor,decision,text}=>{
                tx.commit().map_err(db_error)?;
                tx=c.start_transaction(TxOpts::default()).map_err(db_error)?;
                let (_,used)=lock_usage(&mut tx,space)?;
                let mut current=Locked::get(&a,&mut tx,space,id)?;
                verify(&current)?;
                let created=now();
                let r=&mut current.record;
                if r.feedback.iter().filter(|f|created.saturating_sub(f.created)<60).count()>=15{
                    return Err(Error::Busy)
                }
                let id=Uuid::new_v4().to_string();
                r.add_feedback(Feedback{id:id.clone(),version,anchor,decision,text:text.trim().to_owned(),created,resolved:false})?;
                current.persist(&a,&mut tx,used)?;
                json!({"accepted":true,"receipt":id,"version":version})
            }
            AudienceAction::File{..}=>return Err(Error::BadInput),
        };
        tx.commit().map_err(db_error)?;
        Ok(result)
    }).await?;
    Ok(Json(data).into_response())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn guest_wire_cannot_invoke_owner_or_address_oss() {
        for action in [
            json!({"op":"publish","client":"other"}),
            json!({"op":"resolve","event":"target"}),
            json!({"op":"file","version":1,"index":0,"id":"unknown"}),
            json!({"op":"view","version":1,"owner":true}),
        ] {
            let payload = json!({"delivery":{"token":"a".repeat(64),"operation":action}});
            assert!(serde_json::from_value::<GuestEnvelope>(payload).is_err());
        }
        assert!(digest("123").is_err());
        assert!(digest(&"g".repeat(64)).is_err());
        assert!(digest(&"a".repeat(64)).is_ok());
    }
    #[test]
    fn expiration_and_revocation_are_checked_on_every_request() {
        let mut l = Locked {
            space: [0; 32],
            id: Uuid::nil(),
            record: Record::new("Example".into()).unwrap(),
            expires: now() + 10,
            visits: 0,
            size: 1,
        };
        assert!(verify(&l).is_ok());
        l.expires = 0;
        assert!(matches!(verify(&l), Err(Error::Missing)));
        l.expires = now() + 20;
        l.record.revoke(now());
        assert!(matches!(verify(&l), Err(Error::Missing)));
        assert!(matches!(file_id(&l, 1, 0), Err(Error::Missing)));
        assert!(expiry(0).is_err() && expiry(365).is_err());
    }
}
