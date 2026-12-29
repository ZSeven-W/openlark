//! Native I/O for protected backups and recovery. Only inspection metadata
//! and selected content reach Jian. No path, bearer or key is persisted in the workspace.
mod catalog;
mod scope;
pub(crate) use scope::Scope;
pub(crate) mod sealed;
mod store;
pub use catalog::Scheduler;

use crate::cloud_api::{File, Session};
use openlark_core::{
    continuity::{self as domain, FileItem},
    WorkspaceSnapshot,
};
use openlark_server::migration;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeMap,
    fs,
    io::{Seek, Write},
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
};
use uuid::Uuid;
type Result<T> = std::result::Result<T, String>;
static BACKUP_LOCK: Mutex<()> = Mutex::new(());
static REVIEW: Mutex<Option<(String, migration::Reader)>> = Mutex::new(None);
fn io_error(e: std::io::Error) -> String {
    format!("Backup storage error ({:?})", e.kind())
}
fn remote(e: crate::cloud_api::Error) -> String {
    e.message().to_owned()
}
pub(crate) fn release_review() {
    if let Ok(mut current) = REVIEW.try_lock() {
        *current = None
    }
}

fn make_tar(
    session: Option<&Session>,
    snapshot: &WorkspaceSnapshot,
    revision: u64,
    root: Option<u64>,
    all: bool,
) -> Result<fs::File> {
    let mut subset = match root {
        Some(id) => domain::project(snapshot, id)?,
        None => snapshot.clone(),
    };
    let mut items = if let Some(s) = session {
        s.files().map_err(remote)?
    } else {
        vec![]
    };
    items.sort_by_key(|f| f.id);
    let before = items.clone();
    let linked = domain::attachment_ids(&subset);
    if root.is_some() && !all {
        items.retain(|f| linked.contains(&f.id.to_string()));
    }
    if linked
        .iter()
        .any(|id| !items.iter().any(|f| f.id.to_string() == *id))
    {
        return Err("A referenced file is missing. Check cloud attachments first.".into());
    }
    if session.is_none() && !subset.attachments.is_empty() {
        return Err(
            "Use the self-hosted server --export-cloud command to include this workspace’s files."
                .into(),
        );
    }
    subset.projects.remove("delivery");
    domain::source_index(
        &mut subset,
        items
            .iter()
            .map(|f| format!("/api/cloud/files/{}", f.id))
            .collect(),
    );
    let entries = items
        .iter()
        .map(|f| (f.name.clone(), f.size))
        .collect::<Vec<_>>();
    let mut file = tempfile::tempfile().map_err(io_error)?;
    migration::export(&mut file, &subset, &entries, |i| {
        session
            .ok_or("Sign in to transfer files")?
            .attachment(items[i].id)
            .map_err(remote)
    })?;
    if let Some(s) = session {
        let mut after = s.files().map_err(remote)?;
        after.sort_by_key(|f| f.id);
        if before != after || s.load().map_err(remote)?.saved.revision != revision {
            return Err("Workspace changed during backup, retry".into());
        }
    }
    file.rewind().map_err(io_error)?;
    Ok(file)
}

fn choose(account: &str) -> Result<migration::Reader> {
    let source = rfd::FileDialog::new()
        .add_filter("OpenLark", &["olbak", "tar"])
        .pick_file()
        .ok_or("Cancelled")?;
    if source.extension().is_some_and(|x| x == "olbak") {
        migration::Reader::from_file(sealed::recover(account, &source)?)
    } else {
        migration::Reader::open(&source)
    }
}
fn review(
    account: &str,
    mut reader: migration::Reader,
    session: Option<&Session>,
    revision: u64,
) -> Result<Value> {
    domain::validate(&reader.inspection.snapshot)?;
    reader.inspection.revision = revision;
    if let Some(s) = session {
        if let Ok(q) = s.quota() {
            reader.inspection.used = q.used;
            reader.inspection.limit = q.limit;
        }
    }
    let result = serde_json::to_value(&reader.inspection).map_err(|_| "Unreadable data")?;
    *REVIEW.lock().map_err(|_| "Archive busy")? = Some((account.into(), reader));
    Ok(result)
}

fn matches(s: &Session, entry: &FileItem, file: &File) -> Result<bool> {
    if file.size != entry.size || file.name != entry.name {
        return Ok(false);
    }
    let bytes = s.attachment(file.id).map_err(remote)?;
    Ok(hex::encode(Sha256::digest(bytes)) == entry.sha256)
}
fn upload(
    s: &Session,
    review: &mut migration::Reader,
    index: usize,
    receipts: &BTreeMap<usize, Uuid>,
) -> Result<Uuid> {
    let file = review
        .inspection
        .files
        .get(index)
        .ok_or("Unknown attachment")?
        .clone();
    let current = s.files().map_err(remote)?;
    for candidate in current {
        // Each identical source file still needs its own receipt. Accept
        // retries after a lost response without creating duplicate objects.
        if !receipts.values().any(|v| *v == candidate.id) && matches(s, &file, &candidate)? {
            return Ok(candidate.id);
        }
    }
    let bytes = review.attachment(index)?;
    let new = s.upload_bytes(&file.name, bytes).map_err(remote)?;
    if !matches(s, &file, &new)? {
        return Err("Uploaded file failed verification".into());
    }
    Ok(new.id)
}
fn verify(
    s: &Session,
    review: &migration::Reader,
    receipts: &BTreeMap<usize, Uuid>,
    empty: bool,
) -> Result<()> {
    let current = s.files().map_err(remote)?;
    if empty && current.len() != receipts.len() {
        return Err("The destination already contains unrelated attachments".into());
    }
    for (&i, &id) in receipts {
        let expected = review.inspection.files.get(i).ok_or("Unknown attachment")?;
        let file = current
            .iter()
            .find(|f| f.id == id)
            .ok_or("Attachment no longer exists")?;
        if !matches(s, expected, file)? {
            return Err("Attachment changed during transfer".into());
        }
    }
    Ok(())
}

fn guarded(
    account: &str,
    session: Option<&Session>,
    op: &str,
    data: &Value,
    revision: u64,
) -> Result<Value> {
    let mut guard = REVIEW.lock().map_err(|_| "Archive busy")?;
    let (owner, reader) = guard
        .as_mut()
        .filter(|(id, _)| id == account)
        .ok_or("Choose the archive again")?;
    if owner != account {
        return Err("Wrong account".into());
    }
    let index = data["index"].as_u64().unwrap_or(u64::MAX) as usize;
    match op {
        "extract" => {
            let entry = reader
                .inspection
                .files
                .get(index)
                .ok_or("Unknown attachment")?;
            let path = rfd::FileDialog::new()
                .set_file_name(&entry.name)
                .save_file()
                .ok_or("Cancelled")?;
            let bytes = reader.attachment(index)?;
            let mut file = fs::OpenOptions::new()
                .create_new(true)
                .write(true)
                .open(&path)
                .map_err(io_error)?;
            file.write_all(&bytes).map_err(io_error)?;
            file.sync_all().map_err(io_error)?;
            return Ok(Value::Null);
        }
        "drill" => {
            let stage = tempfile::tempdir().map_err(io_error)?;
            let pack = stage.path().join("reviewed.tar");
            reader.copy_verified(&pack)?;
            let summary = migration::inspect(&pack)?;
            if summary.fingerprint != reader.inspection.fingerprint {
                return Err("Archive changed during review".into());
            }
            migration::import(
                &pack,
                &stage.path().join("test-restore"),
                "restore@localhost.invalid",
                &Uuid::new_v4().to_string(),
                &summary,
            )?;
            return Ok(Value::Null);
        }
        _ => {}
    }
    if data["fingerprint"] != reader.inspection.fingerprint {
        return Err("Archive changed during review".into());
    }
    if op != "verify" && data["revision"].as_u64() != Some(revision) {
        return Err("Workspace changed. Reopen the file.".into());
    }
    let receipts = serde_json::from_value::<BTreeMap<usize, Uuid>>(data["receipts"].clone())
        .map_err(|_| "Invalid attachment receipts")?;
    let empty = data["empty"] == true;
    if op == "validate" && session.is_none() && receipts.is_empty() && !empty {
        return Ok(json!({"fingerprint":reader.inspection.fingerprint}));
    }
    let session = session.ok_or("Sign in to the destination account first")?;
    if op == "transfer" {
        if receipts.is_empty() {
            if session.load().map_err(remote)?.saved.revision != revision {
                return Err("Cloud revision changed".into());
            }
            if empty {
                // Refuse a non-empty target before the first write. A paused
                // run may have left verified files which can be reused.
                for f in session.files().map_err(remote)? {
                    let mut found = false;
                    for entry in &reader.inspection.files {
                        if matches(session, entry, &f)? {
                            found = true;
                            break;
                        }
                    }
                    if !found {
                        return Err("The target contains unrelated files".into());
                    }
                }
            }
        }
        return Ok(json!({"index":index,"id":upload(session,reader,index,&receipts)?}));
    }
    verify(session, reader, &receipts, empty)?;
    let latest = session.load().map_err(remote)?;
    if op == "verify" {
        return serde_json::to_value(latest.snapshot)
            .map_err(|_| "Unable to verify the cloud revision".into());
    }
    if latest.saved.revision != revision {
        return Err("Cloud changed during recovery, review again.".into());
    }
    Ok(json!({"fingerprint":reader.inspection.fingerprint}))
}

pub fn handle(
    op: &str,
    data: Value,
    session: Option<Arc<Session>>,
    snapshot: &WorkspaceSnapshot,
    revision: u64,
    scope: Scope,
) -> Result<Value> {
    if op == "close" {
        release_review();
        return Ok(Value::Null);
    }
    let auth = session.as_deref();
    let account = scope.resolve(op, auth, snapshot)?;
    match op {
        "files" => {
            let files = auth
                .ok_or("Sign in to view cloud attachments")?
                .files()
                .map_err(remote)?;
            Ok(Value::Array(
                files
                    .iter()
                    .map(|f| json!({"name":f.name,"size":f.size,"id":f.id}))
                    .collect(),
            ))
        }
        "archive" => {
            let dest = rfd::FileDialog::new()
                .set_title("Unencrypted workspace · 未加密迁移包")
                .set_file_name("OpenLark.tar")
                .save_file()
                .ok_or("Cancelled")?;
            let mut reader =
                migration::Reader::from_file(make_tar(auth, snapshot, revision, None, true)?)?;
            reader.copy_verified(&dest)?;
            Ok(Value::Null)
        }
        "open" => review(&account, choose(&account)?, auth, revision),
        "load" => {
            let id = serde_json::from_value::<Uuid>(data["id"].clone())
                .map_err(|_| "Choose a backup")?;
            let file = catalog::Catalog::load(&account)?.read(&account, id)?;
            review(&account, file, auth, revision)
        }
        "extract" | "transfer" | "validate" | "verify" | "drill" => {
            guarded(&account, auth, op, &data, revision)
        }
        "key" => {
            sealed::save_key(&account)?;
            Ok(Value::Null)
        }
        "list" => Ok(catalog::Catalog::load(&account)?.summary()),
        "schedule" | "stop" | "backup" | "pin" => {
            let _lock = BACKUP_LOCK
                .try_lock()
                .map_err(|_| "Another backup is running")?;
            let mut config = catalog::Catalog::load(&account)?;
            match op {
                "schedule" => {
                    if auth.is_none() {
                        return Err("Schedule backups from an active hosted account".into());
                    }
                    config.configure(&account, &data)?;
                }
                "stop" => config.stop(),
                "backup" => {
                    config.create(&account, auth, snapshot, revision, catalog::Job::Manual)?
                }
                "pin" => {
                    let id = data["root"].as_u64().ok_or("Choose one project")?;
                    config.create(
                        &account,
                        auth,
                        snapshot,
                        revision,
                        catalog::Job::Pin(id, data["allFiles"] == true),
                    )?;
                    if let Some(session) = auth {
                        session.enable_pins().map_err(remote)?;
                    }
                }
                _ => unreachable!(),
            }
            config.save(&account)?;
            Ok(config.summary())
        }
        _ => Err("Unsupported recovery action".into()),
    }
}

pub(crate) fn has_pin(account: &str) -> bool {
    catalog::Catalog::load(account).is_ok_and(|c| c.has_pin())
}
pub(crate) fn choose_pin(account: &str) -> Result<(WorkspaceSnapshot, Value)> {
    let reader = catalog::Catalog::load(account)?.choose_pin(account)?;
    let snapshot = reader.inspection.snapshot.clone();
    let inspected = review(account, reader, None, 0)?;
    Ok((snapshot, inspected))
}

#[cfg(test)]
mod tests {
    use super::*;
    use openlark_core::{
        hosted::workspace,
        project::{add_item, add_note},
    };
    use std::io::Read;
    #[test]
    fn pin_ciphertext_only_contains_approved_documents_and_verified_blobs() {
        let mut ws = workspace(None, "Demo".into(), "today".into());
        let project = add_item(&mut ws, None, "Launch", "folder");
        let n = add_note(&mut ws, Some(project), "Plan", "approved note");
        add_note(&mut ws, None, "Personal", "DO NOT INCLUDE");
        let mut scoped = domain::project(&ws, project).unwrap();
        let src = "/api/cloud/files/aaaaaaaa-bbbb-cccc-dddd-eeeeeeeeeeee";
        domain::source_index(&mut scoped, vec![src.into()]);
        scoped.doc_contents[0].markdown = format!("approved note [pic]({src})");
        let mut clear = tempfile::tempfile().unwrap();
        migration::export(&mut clear, &scoped, &[("a.png".into(), 4)], |_| {
            Ok(b"blob".to_vec())
        })
        .unwrap();
        let key = sealed::Secret([20; 32]);
        let mut encrypted = tempfile::tempfile().unwrap();
        sealed::encrypt(&mut clear, &mut encrypted, &key).unwrap();
        drop(clear);
        let mut bytes = vec![];
        encrypted.rewind().unwrap();
        encrypted.read_to_end(&mut bytes).unwrap();
        assert!(!bytes.windows(8).any(|b| b == b"approved"));
        let mut archive =
            migration::Reader::from_file(sealed::open(&mut encrypted, &key).unwrap()).unwrap();
        assert!(!serde_json::to_string(&archive.inspection)
            .unwrap()
            .contains("DO NOT INCLUDE"));
        assert_eq!(archive.attachment(0).unwrap(), b"blob");
        let dest = workspace(None, "Restored".into(), "tomorrow".into());
        let report = domain::preview(
            &dest,
            &archive.inspection,
            Some(n),
            domain::RestoreMode::Copy,
        )
        .unwrap();
        assert_eq!(report.files, vec![0]);
        let id = "12345678-1111-2222-3333-aaaaaaaaaaaa";
        let out = domain::apply(
            &dest,
            &archive.inspection,
            Some(n),
            domain::RestoreMode::Copy,
            &BTreeMap::from([(0, id.to_owned())]),
        )
        .unwrap();
        assert_eq!(out.doc_contents.len(), 1);
        assert!(out.doc_contents[0].markdown.contains(id));
        assert!(!out.doc_contents[0].markdown.contains(src));
    }
}
