//! Data-only migrations. Server credentials, sessions, API keys, SQLite files
//! and raw object-store paths are never part of the interchange format.
use crate::{
    db::Db,
    security::{hash_password, DEFAULT_PBKDF2_ITERATIONS},
};
use openlark_core::model::{DocContent, DocMeta, WorkspaceSnapshot};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    collections::HashSet,
    fs,
    io::{self, Read, Write},
    path::Path,
};

mod return_pack;
pub use return_pack::{export_for_cloud, Reader};

type Result<T> = std::result::Result<T, String>;
const MIB: u64 = 1024 * 1024;
const MAX_FILES: usize = 100_000;
fn err(e: impl std::fmt::Display) -> String {
    e.to_string()
}

#[derive(Serialize, Deserialize, Debug, PartialEq)]
#[serde(deny_unknown_fields)]
struct Item {
    name: String,
    size: u64,
    sha256: String,
}
#[derive(Serialize, Deserialize, Debug, PartialEq)]
#[serde(deny_unknown_fields)]
struct Manifest {
    format: String,
    workspace: String,
    files: Vec<Item>,
}
#[derive(Debug, Clone, PartialEq)]
pub struct Summary {
    pub spaces: usize,
    pub docs: usize,
    pub files: usize,
    pub bytes: u64,
    pub fingerprint: String,
}

fn valid_name(name: &str) -> bool {
    !name.trim().is_empty()
        && name.len() <= 768
        && !matches!(name, "." | "..")
        && !name.contains(['/', '\\'])
        && !name.chars().any(char::is_control)
}
fn digest(bytes: &[u8]) -> String {
    hex::encode(Sha256::digest(bytes))
}
fn append<W: Write>(archive: &mut tar::Builder<W>, path: &str, bytes: &[u8]) -> Result<()> {
    let mut header = tar::Header::new_ustar();
    header.set_size(bytes.len() as u64);
    header.set_mode(0o600);
    header.set_cksum();
    archive.append_data(&mut header, path, bytes).map_err(err)
}

/// Collect at most one 20 MiB payload at a time, even for a full 1 GiB account.
pub fn export<W: Write>(
    target: W,
    snapshot: &WorkspaceSnapshot,
    names: &[(String, u64)],
    mut download: impl FnMut(usize) -> Result<Vec<u8>>,
) -> Result<()> {
    if names.len() > MAX_FILES {
        return Err("too many files".into());
    }
    let mut tar = tar::Builder::new(target);
    let mut portable = snapshot.clone();
    openlark_core::hub::teams::sanitize_hub(&mut portable);
    let json = serde_json::to_vec(&portable).map_err(err)?;
    drop(portable);
    if json.len() > 64 * 1024 * 1024 {
        return Err("workspace too large".into());
    }
    append(&mut tar, "workspace.json", &json)?;
    let mut manifest = Manifest {
        format: "openlark-cloud-1".into(),
        workspace: digest(&json),
        files: vec![],
    };
    let mut total = json.len() as u64;
    for (i, (name, size)) in names.iter().enumerate() {
        if !valid_name(name)
            || *size == 0
            || *size > 20 * MIB
            || total.saturating_add(*size) > 1024 * MIB
        {
            return Err("invalid file or size".into());
        }
        let file = download(i)?;
        if file.len() as u64 != *size {
            return Err("incomplete attachment".into());
        }
        total += size;
        manifest.files.push(Item {
            name: name.clone(),
            size: *size,
            sha256: digest(&file),
        });
        append(&mut tar, &format!("files/{i}"), &file)?;
    }
    append(
        &mut tar,
        "manifest.json",
        &serde_json::to_vec(&manifest).map_err(err)?,
    )?;
    tar.finish().map_err(err)
}

struct Checked {
    snapshot: WorkspaceSnapshot,
    manifest: Manifest,
    summary: Summary,
}
fn scan(path: &Path, consume: impl FnMut(usize, &[u8]) -> Result<()>) -> Result<Checked> {
    let mut file = fs::File::open(path).map_err(err)?;
    scan_file(&mut file, consume, &mut Vec::new())
}
fn scan_file(
    file: &mut fs::File,
    mut consume: impl FnMut(usize, &[u8]) -> Result<()>,
    offsets: &mut Vec<u64>,
) -> Result<Checked> {
    if file.metadata().map_err(err)?.len() > 1280 * MIB {
        return Err("archive exceeds size limit".into());
    }
    let mut archive = tar::Archive::new(file);
    let mut snapshot = None;
    let mut expected = String::new();
    let mut files = vec![];
    let mut final_manifest = None;
    let mut total = 0u64;
    for entry in archive.entries().map_err(err)?.raw(true) {
        let mut entry = entry.map_err(err)?;
        if !entry.header().entry_type().is_file() || final_manifest.is_some() {
            return Err("unexpected archive entry".into());
        }
        let name = entry.path_bytes().into_owned();
        let n = entry.size();
        let limit = if snapshot.is_none() {
            64 * MIB
        } else if name == b"manifest.json" {
            96 * MIB
        } else {
            20 * MIB
        };
        if n == 0 || n > limit {
            return Err("invalid entry size".into());
        }
        let mut b = Vec::with_capacity(n as usize);
        entry.read_to_end(&mut b).map_err(err)?;
        if b.len() as u64 != n {
            return Err("truncated archive".into());
        }
        if snapshot.is_none() && name == b"workspace.json" {
            expected = digest(&b);
            snapshot = Some(serde_json::from_slice::<WorkspaceSnapshot>(&b).map_err(err)?);
            total = n;
        } else if snapshot.is_some() && name == b"manifest.json" {
            final_manifest = Some(serde_json::from_slice::<Manifest>(&b).map_err(err)?);
        } else if snapshot.is_some()
            && name == format!("files/{}", files.len()).as_bytes()
            && files.len() < MAX_FILES
        {
            total += n;
            if total > 1024 * MIB {
                return Err("archive exceeds account size limit".into());
            }
            offsets.push(entry.raw_file_position());
            consume(files.len(), &b)?;
            files.push((n, digest(&b)));
        } else {
            return Err("invalid entry order or path".into());
        }
    }
    let manifest = final_manifest.ok_or("missing manifest")?;
    let snapshot = snapshot.ok_or("missing workspace")?;
    if manifest.format != "openlark-cloud-1"
        || expected != manifest.workspace
        || files.len() != manifest.files.len()
        || manifest
            .files
            .iter()
            .zip(&files)
            .any(|(a, (size, hash))| !valid_name(&a.name) || a.size != *size || a.sha256 != *hash)
    {
        return Err("invalid format, unsafe file name or checksum mismatch".into());
    }
    let mut ids = HashSet::new();
    let mut spaces = HashSet::new();
    if snapshot.user.id != 1
        || snapshot.workspaces.is_empty()
        || snapshot.workspaces.iter().any(|w| {
            w.id == 0 || w.owner_id != 1 || w.id >= i64::MAX as u64 || !spaces.insert(w.id)
        })
        || snapshot.docs.iter().any(|d| {
            d.id == 0
                || d.id >= i64::MAX as u64
                || !ids.insert(d.id)
                || !spaces.contains(&d.workspace_id)
        })
    {
        return Err("invalid owner or document identifiers".into());
    }
    let summary = Summary {
        spaces: spaces.len(),
        docs: ids.len(),
        files: files.len(),
        bytes: total,
        fingerprint: digest(&serde_json::to_vec(&manifest).map_err(err)?),
    };
    Ok(Checked {
        snapshot,
        manifest,
        summary,
    })
}

pub fn inspect(path: &Path) -> Result<Summary> {
    Ok(scan(path, |_, _| Ok(()))?.summary)
}

pub fn import(
    path: &Path,
    destination: &Path,
    owner: &str,
    password: &str,
    reviewed: &Summary,
) -> Result<()> {
    if !owner.contains('@') || owner.chars().any(char::is_whitespace) || password.len() < 12 {
        return Err("provide an owner email and a new password of at least 12 characters".into());
    }
    if destination.exists() {
        return Err("destination already exists; choose a new data directory".into());
    }
    let Checked {
        mut snapshot,
        manifest,
        summary,
    } = scan(path, |_, _| Ok(()))?;
    if &summary != reviewed {
        return Err("archive changed after review".into());
    }
    let parent = destination
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    let stage = tempfile::Builder::new()
        .prefix(".ol-import-")
        .tempdir_in(parent)
        .map_err(err)?;
    let db = Db::for_import(stage.path())?;
    let original_urls = openlark_core::continuity::sources(&snapshot);
    if !original_urls.is_empty() && original_urls.len() != manifest.files.len() {
        return Err("Malformed attachment source index".into());
    }
    snapshot.projects.remove("continuity");
    openlark_core::continuity::reset_grants(&mut snapshot)?;
    snapshot.org_members.clear();
    snapshot.collaborators.clear();
    snapshot.user.email = owner.trim().to_ascii_lowercase();
    // Only the new owner can sign in. Imported directory members have no usable password.
    db.persist_full_snapshot_internal(&snapshot, Some("!"))?;
    // Imported private content is available to the new owner only. Reissue
    // any team grants explicitly on the destination instance.
    for w in &snapshot.workspaces {
        db.set_meta(&format!("team:protected:{}", w.id), &w.id.to_string())?;
    }
    let hash = hash_password(password, DEFAULT_PBKDF2_ITERATIONS)?;
    db.update_user_password(1, &hash)?;
    db.set_meta(
        "import_collaborators",
        &serde_json::to_string(&snapshot.collaborators).map_err(err)?,
    )?;
    db.reconcile_next_id()?;
    if !manifest.files.is_empty() {
        let id = db.alloc_id()?;
        let space = &snapshot.workspaces[0];
        let now = chrono::Utc::now().to_rfc3339();
        let mut links = String::new();
        let mut remapped = std::collections::BTreeMap::new();
        let second = scan(path, |i, bytes| {
            let item = manifest.files.get(i).ok_or("archive changed")?;
            if item.sha256 != digest(bytes) {
                return Err("attachment changed".into());
            }
            let f = db.save_attachment(
                id,
                space.id,
                &item.name,
                "application/octet-stream",
                bytes,
                None,
            )?;
            if let Some(original) = original_urls.get(i) {
                remapped.insert(original.clone(), f.meta.url.clone());
            }
            let name = item
                .name
                .replace('[', "(")
                .replace(']', ")")
                .replace('<', "(")
                .replace('>', ")");
            links.push_str(&format!("- [{name}]({})\n", f.meta.url));
            Ok(())
        })?;
        if second.manifest != manifest {
            return Err("archive changed during import".into());
        }
        let ids = snapshot.docs.iter().map(|d| d.id).collect();
        openlark_core::continuity::rewrite_urls(&mut snapshot, &remapped, &ids);
        let space = &snapshot.workspaces[0];
        snapshot.docs.push(DocMeta {
            id,
            workspace_id: space.id,
            parent_id: None,
            title: "云空间附件".into(),
            kind: "doc".into(),
            icon: "".into(),
            creator_name: snapshot.user.name.clone(),
            location: space.name.clone(),
            starred: false,
            pinned: false,
            trashed: false,
            deleted_at: None,
            created_at: now.clone(),
            updated_at: now,
        });
        snapshot.doc_contents.push(DocContent {
            doc_id: id,
            markdown: links,
            callout: None,
            revision: 1,
            comments: vec![],
        });
        db.persist_full_snapshot_internal(&snapshot, Some("!"))?;
    }
    db.set_meta("seeded", "1")?;
    db.reconcile_next_id()?;
    let loaded = db.load_snapshot()?;
    if loaded.docs.len() != snapshot.docs.len()
        || loaded.attachments.len() != manifest.files.len()
        || loaded.user.email != snapshot.user.email
    {
        return Err("import verification failed".into());
    }
    drop(db);
    // Reserve a brand-new directory atomically. Never replace an existing DB.
    let mut dir = fs::DirBuilder::new();
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt;
        dir.mode(0o700);
    }
    dir.create(destination).map_err(err)?;
    let result = (|| {
        for name in ["blobs", "openlark.db"] {
            fs::rename(stage.path().join(name), destination.join(name)).map_err(err)?;
        }
        Ok(())
    })();
    if result.is_err() {
        let _ = fs::rename(destination.join("blobs"), stage.path().join("blobs"));
        let _ = fs::remove_dir(destination);
    }
    result
}

pub fn command(
    archive: &Path,
    target: Option<&Path>,
    owner: Option<&str>,
    dry_run: bool,
) -> Result<()> {
    let report = inspect(archive)?;
    println!(
        "Verified {} spaces, {} documents, {} attachments ({} bytes).",
        report.spaces, report.docs, report.files, report.bytes
    );
    if dry_run {
        return Ok(());
    }
    let destination = target.ok_or("specify --data-dir with a new directory")?;
    let email = owner.ok_or("specify --owner-email")?;
    let mut password = String::new();
    eprintln!("Read the new owner's password from stdin (12+ characters).");
    io::stdin().read_line(&mut password).map_err(err)?;
    import(
        archive,
        destination,
        email,
        password.trim_end_matches(['\r', '\n']),
        &report,
    )?;
    println!(
        "Imported to {}. Start openlark-server --data-dir with this directory.",
        destination.display()
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::security::verify_password;
    use openlark_core::hosted::workspace;
    #[test]
    fn migration_keeps_documents_and_duplicate_named_files_without_demo_or_sign_in_state() {
        let dir = tempfile::tempdir().unwrap();
        let pack = dir.path().join("private.tar");
        let mut snap = workspace(None, "Fixture".into(), "2026-12-01".into());
        let mut doc = openlark_core::seed::default_snapshot().docs[0].clone();
        doc.workspace_id = 1;
        doc.id = 88;
        doc.title = "Only real document".into();
        doc.parent_id = None;
        snap.docs.push(doc);
        snap.doc_contents.push(DocContent {
            doc_id: 88,
            markdown: "contents".into(),
            callout: None,
            revision: 3,
            comments: vec![],
        });
        export(
            fs::File::create(&pack).unwrap(),
            &snap,
            &[("同名.png".into(), 3), ("同名.png".into(), 3)],
            |i| Ok(vec![i as u8; 3]),
        )
        .unwrap();
        let summary = inspect(&pack).unwrap();
        assert_eq!((summary.docs, summary.spaces, summary.files), (1, 1, 2));
        let output = dir.path().join("new");
        import(
            &pack,
            &output,
            "owner@example.org",
            "a-new-password",
            &summary,
        )
        .unwrap();
        assert!(import(
            &pack,
            &output,
            "owner@example.org",
            "other-password",
            &summary
        )
        .is_err());
        let db = Db::open_path(&output).unwrap();
        let restored = db.load_snapshot().unwrap();
        assert_eq!(restored.docs.len(), 2);
        assert_eq!(restored.attachments.len(), 2);
        assert!(restored.collaborators.is_empty() && restored.org_members.is_empty());
        assert!(restored
            .doc_contents
            .iter()
            .any(|c| c.markdown == "contents"));
        let mut values = vec![];
        for file in &restored.attachments {
            let f = db.get_attachment(file.id).unwrap().unwrap();
            values.push(db.get_blob(&f.blob_key).unwrap().unwrap());
        }
        values.sort();
        assert_eq!(values, vec![vec![0; 3], vec![1; 3]]);
        let admin = db.user_by_email("owner@example.org").unwrap().unwrap();
        assert!(verify_password("a-new-password", &admin.password_hash));
        assert!(!verify_password("openlark123", &admin.password_hash));
        let mut bytes = fs::read(&pack).unwrap();
        let i = bytes.windows(8).position(|b| b == b"contents").unwrap();
        bytes[i] = b'x';
        fs::write(&pack, bytes).unwrap();
        assert!(inspect(&pack).is_err());
        assert!(import(
            &pack,
            &dir.path().join("bad"),
            "owner@example.org",
            "a-new-password",
            &summary
        )
        .is_err());
        assert!(!dir.path().join("bad").exists());
    }

    #[test]
    fn empty_account_and_untrusted_paths() {
        let dir = tempfile::tempdir().unwrap();
        let snapshot = workspace(None, "空".into(), "today".into());
        for name in ["../../file", "/etc/file", "a\\b", "..", "\n"] {
            assert!(
                export(Vec::new(), &snapshot, &[(name.into(), 2)], |_| Ok(vec![
                    0;
                    2
                ]))
                .is_err()
            );
        }
        let pack = dir.path().join("empty.tar");
        export(
            fs::File::create(&pack).unwrap(),
            &snapshot,
            &[],
            |_| unreachable!(),
        )
        .unwrap();
        let ready = inspect(&pack).unwrap();
        let out = dir.path().join("ok");
        import(&pack, &out, "test@example.org", "new-passphrase", &ready).unwrap();
        let restored = Db::open_path(&out).unwrap().load_snapshot().unwrap();
        assert!(
            restored.docs.is_empty()
                && restored.attachments.is_empty()
                && restored.org_members.is_empty()
        );
        assert_eq!(restored.workspaces.len(), 1);
    }
}
