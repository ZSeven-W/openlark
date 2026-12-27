use super::*;
use axum::extract::Path;
use uuid::Uuid;

pub(super) fn object(space: &Space, id: Uuid) -> String {
    format!("web/v1/{}/{}", hex::encode(space), id.simple())
}
fn filename(h: &HeaderMap) -> Result<String> {
    let s = h
        .get("x-openlark-name")
        .and_then(|s| s.to_str().ok())
        .ok_or(Error::BadInput)?;
    let name = urlencoding::decode(s)
        .map_err(|_| Error::BadInput)?
        .trim()
        .to_owned();
    if name.is_empty()
        || name.len() > 768
        || name == "."
        || name == ".."
        || name.contains(['/', '\\'])
        || name.chars().any(char::is_control)
    {
        return Err(Error::BadInput);
    }
    Ok(name)
}

pub async fn list(State(a): State<Arc<Storage>>, h: HeaderMap) -> Result<Json<Value>> {
    let space = identity(&a.ticket_key, &h)?;
    let mut result = Vec::new();
    for (id, name, size) in a.db.files(space).await? {
        let id = Uuid::from_slice(&id).map_err(|_| Error::Data)?;
        let name = a
            .vault
            .open(&format!("name/{}", object(&space, id)), &name)?;
        let name = String::from_utf8(name).map_err(|_| Error::Data)?;
        result.push(json!({"id":id,"name":name,"size":size}));
    }
    Ok(Json(json!(result)))
}

pub(super) fn oss_error(err: opendal::Error) -> Error {
    eprintln!("OSS operation failed: {:?}", err.kind());
    Error::Storage
}

pub async fn upload(State(a): State<Arc<Storage>>, h: HeaderMap, b: Bytes) -> Result<Json<Value>> {
    let space = identity(&a.ticket_key, &h)?;
    let _permit = a.transfers.try_acquire().map_err(|_| Error::Busy)?;
    let name = filename(&h)?;
    if b.is_empty() {
        return Err(Error::BadInput);
    }
    if a.db.usage(space).await?.saturating_add(b.len() as u64) > db::FREE_BYTES {
        return Err(Error::Quota);
    }
    let id = Uuid::new_v4();
    let path = object(&space, id);
    let meta = a.vault.seal(&format!("name/{path}"), name.as_bytes())?;
    let payload = a.vault.seal(&path, &b)?;
    a.oss.write(&path, payload).await.map_err(oss_error)?;
    if let Err(e) =
        a.db.insert_file(space, *id.as_bytes(), meta, b.len() as u64)
            .await
    {
        // If the write outcome is ambiguous, never delete a potentially committed object.
        if matches!(
            a.db.file_exists(space, *id.as_bytes()).await,
            Err(Error::Missing)
        ) {
            let _ = a.oss.delete(&path).await;
        }
        return Err(e);
    }
    Ok(Json(json!({"id":id,"name":name,"size":b.len()})))
}

pub async fn download(
    State(a): State<Arc<Storage>>,
    h: HeaderMap,
    Path(id): Path<Uuid>,
) -> Result<Response> {
    let space = identity(&a.ticket_key, &h)?;
    let _permit = a.transfers.try_acquire().map_err(|_| Error::Busy)?;
    a.db.file_exists(space, *id.as_bytes()).await?;
    let path = object(&space, id);
    let encrypted = a.oss.read(&path).await.map_err(oss_error)?;
    let body = a.vault.open(&path, &encrypted.to_bytes())?;
    Ok((
        [
            ("content-type", "application/octet-stream"),
            ("content-disposition", "attachment"),
        ],
        body,
    )
        .into_response())
}

pub async fn remove(
    State(a): State<Arc<Storage>>,
    h: HeaderMap,
    Path(id): Path<Uuid>,
) -> Result<StatusCode> {
    let space = identity(&a.ticket_key, &h)?;
    a.db.file_exists(space, *id.as_bytes()).await?;
    a.oss.delete(&object(&space, id)).await.map_err(oss_error)?;
    a.db.remove_file(space, *id.as_bytes()).await?;
    Ok(StatusCode::NO_CONTENT)
}

#[test]
fn no_file_paths() {
    let mut h = HeaderMap::new();
    for name in ["..", "dir%2Fdoc", "%0A", "%5Cfile"] {
        h.insert("x-openlark-name", name.parse().unwrap());
        assert!(filename(&h).is_err());
    }
}
