//! The archive carries only the workspace data. Its administrator account
//! is newly provisioned on the target, with a password supplied at import.
use crate::cloud_api::{Error, Result, Session};
use openlark_core::model::WorkspaceSnapshot;
use openlark_server::migration;
use std::path::Path;

impl Session {
    pub fn backup(&self, path: &Path, snapshot: &WorkspaceSnapshot, revision: u64) -> Result<()> {
        let mut files = self.files()?;
        files.sort_by_key(|f| f.id);
        let entries = files
            .iter()
            .map(|f| (f.name.clone(), f.size))
            .collect::<Vec<_>>();
        let mut pending = tempfile::NamedTempFile::new_in(path.parent().ok_or(Error::File)?)
            .map_err(|_| Error::File)?;
        let mut fault = None;
        let mut portable = snapshot.clone();
        portable.projects.remove("delivery");
        openlark_core::continuity::source_index(
            &mut portable,
            files
                .iter()
                .map(|f| format!("/api/cloud/files/{}", f.id))
                .collect(),
        );
        migration::export(&mut pending, &portable, &entries, |i| {
            self.attachment(files[i].id).map_err(|e| {
                fault = Some(e);
                "download interrupted".to_string()
            })
        })
        .map_err(|_| fault.unwrap_or(Error::File))?;
        let mut after = self.files()?;
        after.sort_by_key(|f| f.id);
        if after != files || self.load()?.saved.revision != revision {
            return Err(Error::Conflict);
        }
        pending.as_file_mut().sync_all().map_err(|_| Error::File)?;
        migration::inspect(pending.path()).map_err(|_| Error::File)?;
        pending.persist_noclobber(path).map_err(|_| Error::File)?;
        Ok(())
    }
}
