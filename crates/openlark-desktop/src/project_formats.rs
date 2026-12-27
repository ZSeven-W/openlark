//! File-system boundary for reviewed project imports and portable ZIP exports.
use crate::cloud_api::Session;
use base64::{engine::general_purpose::STANDARD, Engine};
use openlark_core::formats::{SourceFile, MAX_ARCHIVE, MAX_FILE, MAX_FILES};
use serde_json::{json, Value};
use std::{
    fs,
    io::{Read, Write},
    path::{Path, PathBuf},
};

#[derive(Default)]
struct Batch {
    files: Vec<SourceFile>,
    errors: Vec<String>,
    bytes: usize,
    visited: usize,
}
impl Batch {
    fn visit(&mut self, root: &Path, path: &Path) -> Result<(), String> {
        let relative = path
            .strip_prefix(root)
            .map_err(|_| "Invalid relative path")?;
        if relative.components().count() > 96 || self.visited >= MAX_FILES * 2 {
            return Err("Too many directory entries".into());
        }
        self.visited += 1;
        let Some(name) = relative.to_str() else {
            self.errors.push("Unrecognized filename encoding".into());
            return Ok(());
        };
        let name = name.replace(std::path::MAIN_SEPARATOR, "/");
        if name
            .split('/')
            .any(|p| p.starts_with('.') || p == "__MACOSX")
        {
            return Ok(());
        }
        let meta = match fs::symlink_metadata(path) {
            Err(_) => {
                self.errors.push(format!("{name}: inaccessible"));
                return Ok(());
            }
            Ok(m) => m,
        };
        #[cfg(windows)]
        {
            use std::os::windows::fs::MetadataExt;
            if meta.file_attributes() & 0x400 != 0 {
                self.errors.push(format!("{name}: junction skipped"));
                return Ok(());
            }
        }
        if meta.file_type().is_symlink() {
            self.errors.push(format!("{name}: symlink skipped"));
            return Ok(());
        }
        if meta.is_dir() {
            let Ok(entries) = fs::read_dir(path) else {
                self.errors.push(format!("{name}: unreadable folder"));
                return Ok(());
            };
            for entry in entries {
                match entry {
                    Ok(entry) => self.visit(root, &entry.path())?,
                    Err(_) => self.errors.push(format!("{name}: unreadable entry")),
                }
            }
            return Ok(());
        }
        if !meta.is_file() {
            return Ok(());
        }
        if self.files.len() >= MAX_FILES {
            return Err("Too many files in batch".into());
        }
        let limit = if name.to_ascii_lowercase().ends_with(".zip") {
            MAX_ARCHIVE
        } else {
            MAX_FILE
        };
        if meta.len() > limit as u64 {
            self.errors
                .push(format!("{name}: exceeds {} MiB", limit / 1024 / 1024));
            return Ok(());
        }
        if self.bytes.saturating_add(meta.len() as usize) > MAX_ARCHIVE {
            return Err("Select at most 64 MiB per batch".into());
        }
        let mut data = Vec::new();
        let limit = limit.min(MAX_ARCHIVE - self.bytes);
        match fs::File::open(path).and_then(|f| f.take(limit as u64 + 1).read_to_end(&mut data)) {
            Ok(n) if n <= limit && n as u64 == meta.len() => {
                self.bytes += n;
                self.files.push(SourceFile { path: name, data });
            }
            _ => self
                .errors
                .push(format!("{name}: unreadable or changed during import")),
        }
        Ok(())
    }
}

pub fn handle(op: &str, data: Value, _session: Option<&Session>) -> Result<Value, String> {
    let dialog = rfd::FileDialog::new();
    let paths = match op {
        "files" => dialog.pick_files().unwrap_or_default(),
        "folder" => dialog.pick_folder().into_iter().collect(),
        "drop" => vec![PathBuf::from(
            data.get("path")
                .and_then(Value::as_str)
                .ok_or("Missing dropped path")?,
        )],
        "save" => {
            let Some(path) = dialog
                .add_filter("ZIP", &["zip"])
                .set_file_name("OpenLark-export.zip")
                .save_file()
            else {
                return Ok(json!({"saved":false}));
            };
            let bytes = STANDARD
                .decode(data["data"].as_str().ok_or("Missing archive")?)
                .map_err(|_| "Invalid archive")?;
            let parent = path.parent().ok_or("Invalid destination")?;
            let mut out =
                tempfile::NamedTempFile::new_in(parent).map_err(|_| "Cannot open destination")?;
            out.write_all(&bytes)
                .and_then(|_| out.as_file().sync_all())
                .map_err(|_| "Cannot write archive")?;
            // The native save panel handles explicit overwrite consent.
            out.persist(path)
                .map_err(|_| "Cannot finish writing archive")?;
            return Ok(json!({"saved":true}));
        }
        _ => return Err("Unknown file action".into()),
    };
    let mut batch = Batch::default();
    for path in &paths {
        let parent = path
            .parent()
            .ok_or("Select a folder below the filesystem root")?;
        batch.visit(parent, path)?;
    }
    Ok(json!({"files":batch.files,"errors":batch.errors}))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn hidden_files_are_not_published() {
        let root = tempfile::tempdir().unwrap();
        let folder = root.path().join("notes");
        fs::create_dir_all(folder.join(".obsidian")).unwrap();
        fs::write(folder.join("note.md"), "OK").unwrap();
        fs::write(folder.join(".obsidian/private"), "NO").unwrap();
        #[cfg(unix)]
        std::os::unix::fs::symlink(folder.join(".obsidian/private"), folder.join("alias")).unwrap();
        let result = handle("drop", json!({"path":folder}), None).unwrap();
        let rows = result["files"].as_array().unwrap();
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0]["path"], "notes/note.md");
        assert!(!result.to_string().contains(root.path().to_str().unwrap()));
    }
}
