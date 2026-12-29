//! Source-side export for self-host -> cloud, and verified archive inspection.
use super::*;
use crate::storage::BlobBackend;
use openlark_core::continuity::{self, FileItem, Inspection};
use std::io::{Seek, SeekFrom};

/// Archive handles are process-local. Retain the same file descriptor used in
/// validation and independently hash each requested payload before handing it off.
pub struct Reader {
    file: fs::File,
    offsets: Vec<u64>,
    pub inspection: Inspection,
}
impl Reader {
    pub fn open(path: &Path) -> Result<Self> {
        Self::from_file(fs::File::open(path).map_err(err)?)
    }
    pub fn from_file(mut file: fs::File) -> Result<Self> {
        file.rewind().map_err(err)?;
        let mut offsets = vec![];
        let data = scan_file(&mut file, |_, _| Ok(()), &mut offsets)?;
        let items = data
            .manifest
            .files
            .into_iter()
            .map(|f| FileItem {
                name: f.name,
                size: f.size,
                sha256: f.sha256,
            })
            .collect();
        Ok(Self {
            file,
            offsets,
            inspection: Inspection {
                snapshot: data.snapshot,
                files: items,
                fingerprint: data.summary.fingerprint,
                used: 0,
                limit: continuity::MAX_TOTAL,
                revision: 0,
            },
        })
    }
    pub fn copy_verified(&mut self, destination: &Path) -> Result<()> {
        let parent = destination
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
            .unwrap_or_else(|| Path::new("."));
        let mut file = tempfile::NamedTempFile::new_in(parent).map_err(err)?;
        self.file.rewind().map_err(err)?;
        std::io::copy(&mut self.file, &mut file).map_err(err)?;
        file.as_file().sync_all().map_err(err)?;
        if inspect(file.path())?.fingerprint != self.inspection.fingerprint {
            return Err("Source changed after review".into());
        }
        file.persist_noclobber(destination).map_err(err)?;
        Ok(())
    }
    pub fn attachment(&mut self, i: usize) -> Result<Vec<u8>> {
        let offset = self.offsets.get(i).ok_or("Missing file")?;
        let item = self.inspection.files.get(i).ok_or("Archive changed")?;
        self.file.seek(SeekFrom::Start(*offset)).map_err(err)?;
        let mut data = vec![0; item.size as usize];
        self.file.read_exact(&mut data).map_err(err)?;
        if digest(&data) != item.sha256 {
            return Err("Attachment changed after verification".into());
        }
        Ok(data)
    }
}

fn check_blob_key(db: &Db, backend: &BlobBackend, key: &str) -> Result<()> {
    use std::path::Component;
    let relative = Path::new(key);
    if key.is_empty()
        || key.contains('\\')
        || relative
            .components()
            .any(|c| !matches!(c, Component::Normal(_)))
    {
        return Err("Invalid attachment location".into());
    }
    if let BlobBackend::LocalFs(_) = backend {
        let root = db.blobs_dir.as_ref().ok_or("No blob directory")?;
        let file = root.join(relative);
        if root.is_symlink()
            || !file
                .canonicalize()
                .map_err(err)?
                .starts_with(root.canonicalize().map_err(err)?)
            || file.metadata().map_err(err)?.len() > continuity::MAX_ATTACHMENT
        {
            return Err("Attachment is outside the data directory or exceeds 20 MiB".into());
        }
    }
    Ok(())
}

/// A local operator already has access to the source DB. Require a matching
/// sole owner and refuse mixed-tenancy exports. No database keys or sessions
/// are copied. S3 reads are limited to existing, verified attachment records.
pub fn export_for_cloud(
    root: &Path,
    owner: &str,
    destination: &Path,
    dry_run: bool,
) -> Result<Summary> {
    if !dry_run && destination.exists() {
        return Err("Destination already exists".into());
    }
    let db = Db::open_for_export(root)?;
    let mut snapshot = db.load_snapshot()?;
    let verified = db
        .user_by_email(&owner.trim().to_ascii_lowercase())?
        .ok_or("Unknown workspace owner")?;
    if !owner.contains('@')
        || verified.user.id != snapshot.user.id
        || snapshot
            .workspaces
            .iter()
            .any(|w| w.owner_id != verified.user.id)
    {
        return Err("Cannot include another owner's workspace".into());
    }
    snapshot.collaborators.clear();
    snapshot.org_members.clear();
    snapshot.notifications.clear();
    snapshot.channels.clear();
    snapshot.messages.clear();
    snapshot.projects.retain(|k, _| {
        matches!(
            k.as_str(),
            "knowledge" | "references" | "formats" | "automation"
        ) || openlark_core::hub::teams::portable_area(k)
    });
    continuity::validate(&snapshot)?;
    let backend = BlobBackend::from_env(
        db.clone(),
        reqwest::Client::builder()
            .redirect(reqwest::redirect::Policy::none())
            .timeout(std::time::Duration::from_secs(120))
            .build()
            .map_err(err)?,
    );
    let records = snapshot
        .attachments
        .iter()
        .map(|meta| {
            let entry = db.get_attachment(meta.id)?.ok_or("Unknown stored file")?;
            if !snapshot
                .docs
                .iter()
                .any(|d| d.id == entry.meta.doc_id && d.workspace_id == entry.workspace_id)
            {
                return Err("Attachment is not part of this export".into());
            }
            check_blob_key(&db, &backend, &entry.blob_key)?;
            Ok(entry)
        })
        .collect::<Result<Vec<_>>>()?;
    let names = records
        .iter()
        .map(|r| (r.meta.name.clone(), r.meta.size))
        .collect::<Vec<_>>();
    continuity::source_index(
        &mut snapshot,
        records.iter().map(|r| r.meta.url.clone()).collect(),
    );
    let parent = destination
        .parent()
        .filter(|d| !d.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    let mut stage = if dry_run {
        tempfile::NamedTempFile::new()
    } else {
        tempfile::NamedTempFile::new_in(parent)
    }
    .map_err(err)?;
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(err)?;
    export(stage.as_file_mut(), &snapshot, &names, |i| {
        let entry = &records[i];
        let bytes = runtime
            .block_on(backend.get_blob(&entry.blob_key))?
            .ok_or("Missing attachment bytes")?;
        if digest(&bytes) != entry.sha256 {
            return Err("Corrupt attachment, no package written".into());
        }
        Ok(bytes)
    })?;
    stage.as_file_mut().sync_all().map_err(err)?;
    let summary = inspect(stage.path())?;
    if !dry_run {
        stage.persist_noclobber(destination).map_err(err)?;
    }
    Ok(summary)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn self_host_archive_matches_owner_and_restores_blob_without_authorizations() {
        let dir = tempfile::tempdir().unwrap();
        let src = dir.path().join("src.tar");
        let root = dir.path().join("host");
        let output = dir.path().join("return.tar");
        let snapshot = openlark_core::hosted::workspace(None, "Kay".into(), "today".into());
        export(
            fs::File::create(&src).unwrap(),
            &snapshot,
            &[("plan.txt".into(), 4)],
            |_| Ok(b"test".to_vec()),
        )
        .unwrap();
        let inspection = inspect(&src).unwrap();
        import(
            &src,
            &root,
            "owner@example.org",
            "new-password",
            &inspection,
        )
        .unwrap();
        assert!(export_for_cloud(&root, "not-owner@example.org", &output, false).is_err());
        assert!(!output.exists());
        let preview = export_for_cloud(&root, "owner@example.org", &output, true).unwrap();
        assert!(!output.exists());
        let summary = export_for_cloud(&root, "owner@example.org", &output, false).unwrap();
        assert_eq!(summary, preview);
        assert_eq!(summary.files, 1);
        assert!(export_for_cloud(&root, "owner@example.org", &output, false).is_err());
        let mut reader = Reader::open(&output).unwrap();
        assert_eq!(reader.attachment(0).unwrap(), b"test");
        assert!(reader.attachment(1).is_err());
        assert!(reader.inspection.snapshot.collaborators.is_empty());
        let raw = fs::read(output).unwrap();
        assert!(!raw.windows(12).any(|s| s == b"new-password"));
        assert!(Db::open_for_export(&root)
            .unwrap()
            .set_meta("mutate", "x")
            .is_err())
    }
}
