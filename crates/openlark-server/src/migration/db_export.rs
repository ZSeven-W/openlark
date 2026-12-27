use super::*;

/// Pin an existing SQLite snapshot. Never create, seed, or migrate the source.
/// The temporary view keeps exports from 0.5.3 (prior to project_state) readable.
impl Db {
    pub(crate) fn open_for_export(root: &Path) -> Result<Self, String> {
        let path = root.join("openlark.db");
        if !root.is_dir() || !path.is_file() || path.is_symlink() {
            return Err("Expected an existing --data-dir with openlark.db".into());
        }
        let connection =
            Connection::open_with_flags(&path, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY)
                .map_err(|e| e.to_string())?;
        connection
            .execute_batch("BEGIN DEFERRED TRANSACTION")
            .map_err(|e| e.to_string())?;
        if !connection.query_row("SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE type='table' AND name='project_state')",[],|r|r.get::<_,bool>(0)).map_err(|e|e.to_string())?{
            connection.execute_batch("CREATE TEMP TABLE project_state(id INTEGER, state_json TEXT)").map_err(|e|e.to_string())?;
        }
        connection
            .execute_batch("PRAGMA query_only=ON")
            .map_err(|e| e.to_string())?;
        Ok(Self {
            conn: Arc::new(Mutex::new(connection)),
            db_path: Some(path),
            blobs_dir: Some(root.join("blobs")),
            server_key: [0; 32],
        })
    }
}
