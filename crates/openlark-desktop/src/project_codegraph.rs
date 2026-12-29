//! Read-only, user-selected local source import. No absolute path, Git
//! credential, repository URL or file contents are sent to a cloud service.
use openlark_core::hub::{
    codegraph::{allowed, safe_segment, Batch, Source, MAX_FILE, MAX_FILES, MAX_TOTAL},
    digest,
};
use serde_json::Value;
use std::{
    fs,
    io::{BufRead, BufReader, Read, Write},
    path::Path,
    process::{Command, Stdio},
};

const LIMIT: &str = "请缩小选择范围 · Select a smaller folder (8 MiB / 1,024 files)";
const READ: &str = "无法读取源码 · Failed to read source";
const GIT: &str = "请选择 Git 仓库根目录和有效提交 · Select a Git root and a local commit";
fn git(root: &Path) -> Command {
    let mut cmd = Command::new("git");
    cmd.current_dir(root)
        .env_remove("GIT_DIR")
        .env_remove("GIT_WORK_TREE")
        .env("GIT_TERMINAL_PROMPT", "0")
        .env("GIT_NO_LAZY_FETCH", "1")
        .env("GIT_NO_REPLACE_OBJECTS", "1")
        .args([
            "--no-pager",
            "--no-optional-locks",
            "-c",
            "core.fsmonitor=false",
            "-c",
            "protocol.allow=never",
        ])
        .stdin(Stdio::null())
        .stderr(Stdio::null());
    cmd
}
fn read_git(root: &Path, args: &[&str], limit: usize) -> Result<String, String> {
    let mut child = git(root)
        .args(args)
        .stdout(Stdio::piped())
        .spawn()
        .map_err(|_| GIT)?;
    let mut buf = Vec::new();
    let valid = child
        .stdout
        .take()
        .ok_or(GIT)?
        .take(limit as u64 + 1)
        .read_to_end(&mut buf)
        .is_ok();
    if !valid || buf.len() > limit {
        let _ = child.kill();
        let _ = child.wait();
        return Err(LIMIT.into());
    }
    if !child.wait().map_err(|_| GIT)?.success() {
        return Err(GIT.into());
    }
    String::from_utf8(buf).map_err(|_| READ.into())
}

fn object_id(value: &str) -> bool {
    (7..=64).contains(&value.len()) && value.bytes().all(|b| b.is_ascii_hexdigit())
}
fn commit_info(root: &Path, revision: &str) -> Result<(String, String), String> {
    if !root.join(".git").exists() {
        return Err(GIT.into());
    }
    let path = read_git(root, &["rev-parse", "--show-toplevel"], 8192)?;
    if Path::new(path.trim_end()).canonicalize().ok().as_deref() != Some(root) {
        return Err(GIT.into());
    }
    let branch = read_git(root, &["rev-parse", "--abbrev-ref", "HEAD"], 512)?;
    let rev = if revision.is_empty() || revision == "HEAD" {
        "HEAD"
    } else if object_id(revision) {
        revision
    } else {
        return Err(GIT.into());
    };
    let sha = read_git(
        root,
        &["rev-parse", "--verify", &format!("{rev}^{{commit}}")],
        128,
    )?;
    if !object_id(sha.trim()) {
        return Err(GIT.into());
    }
    if rev != "HEAD" {
        read_git(
            root,
            &["merge-base", "--is-ancestor", sha.trim(), "HEAD"],
            64,
        )?;
    }
    Ok((branch.trim().to_owned(), sha.trim().to_owned()))
}

#[derive(Default)]
struct Files {
    files: Vec<Source>,
    total: usize,
    skipped: usize,
}
impl Files {
    fn append(&mut self, path: &str, bytes: Vec<u8>) -> Result<(), String> {
        if bytes.len() > MAX_FILE
            || self.files.len() >= MAX_FILES
            || self.total + bytes.len() > MAX_TOTAL
        {
            return Err(LIMIT.into());
        }
        let Ok(body) = String::from_utf8(bytes) else {
            self.skipped += 1;
            return Ok(());
        };
        if body.contains('\0') {
            self.skipped += 1;
            return Ok(());
        }
        self.total += body.len();
        self.files.push(Source {
            path: path.to_owned(),
            body,
        });
        Ok(())
    }
}
fn committed(root: &Path, commit: &str) -> Result<Files, String> {
    let records = read_git(
        root,
        &["ls-tree", "-rlz", "--full-tree", commit],
        16 * 1024 * 1024,
    )?;
    let mut child = git(root)
        .args(["cat-file", "--batch"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .map_err(|_| GIT)?;
    let result = (|| {
        let mut items = Files::default();
        let mut input = child.stdin.take().ok_or(GIT)?;
        let mut output = BufReader::new(child.stdout.take().ok_or(GIT)?);
        for record in records.split_terminator('\0') {
            let (meta, path) = record.split_once('\t').ok_or(GIT)?;
            let columns = meta.split_whitespace().collect::<Vec<_>>();
            if columns.len() != 4
                || !matches!(columns[0], "100644" | "100755")
                || columns[1] != "blob"
                || !allowed(path)
            {
                continue;
            }
            let size: usize = columns[3].parse().map_err(|_| GIT)?;
            if size > MAX_FILE {
                items.skipped += 1;
                continue;
            }
            let oid = columns[2];
            if !object_id(oid) {
                return Err(GIT.to_string());
            }
            writeln!(&mut input, "{oid}").map_err(|_| GIT)?;
            let mut header = String::new();
            output.read_line(&mut header).map_err(|_| GIT)?;
            if header.trim() != format!("{oid} blob {size}") {
                return Err(GIT.to_string());
            }
            let mut bytes = vec![0; size + 1];
            output.read_exact(&mut bytes).map_err(|_| GIT)?;
            if bytes.pop() != Some(b'\n') {
                return Err(GIT.to_string());
            }
            items.append(path, bytes)?;
        }
        Ok(items)
    })();
    if result.is_err() {
        let _ = child.kill();
    }
    let status = child.wait().map_err(|_| GIT)?;
    if result.is_ok() && !status.success() {
        return Err(GIT.into());
    }
    result
}

fn working_tree(root: &Path) -> Result<Files, String> {
    let mut dirs = vec![root.to_owned()];
    let mut items = Files::default();
    let mut visited = 0usize;
    while let Some(dir) = dirs.pop() {
        if dir.canonicalize().ok().as_ref() != Some(&dir) || !dir.starts_with(root) {
            return Err(READ.into());
        }
        for entry in fs::read_dir(dir).map_err(|_| READ)? {
            visited += 1;
            if visited > 50_000 {
                return Err(LIMIT.into());
            }
            let entry = entry.map_err(|_| READ)?;
            let Some(name) = entry.file_name().to_str().map(str::to_owned) else {
                continue;
            };
            if !safe_segment(&name) {
                continue;
            }
            let path = entry.path();
            let ty = entry.file_type().map_err(|_| READ)?;
            let rel = path.strip_prefix(root).map_err(|_| READ)?;
            if ty.is_dir() {
                if rel.components().count() > 40 {
                    return Err(LIMIT.into());
                }
                dirs.push(path);
            } else if ty.is_file() {
                let relative = rel
                    .to_str()
                    .ok_or(READ)?
                    .replace(std::path::MAIN_SEPARATOR, "/");
                if !allowed(&relative) {
                    continue;
                }
                if path.canonicalize().ok().as_ref() != Some(&path) {
                    return Err(READ.into());
                }
                let mut bytes = Vec::new();
                fs::File::open(&path)
                    .map_err(|_| READ)?
                    .take(MAX_FILE as u64 + 1)
                    .read_to_end(&mut bytes)
                    .map_err(|_| READ)?;
                if path.canonicalize().ok().as_ref() != Some(&path) {
                    return Err(READ.into());
                }
                if bytes.len() > MAX_FILE {
                    items.skipped += 1;
                    continue;
                }
                items.append(&relative, bytes)?;
            }
        }
    }
    Ok(items)
}

fn collect(root: &Path, working: bool, revision: &str) -> Result<Batch, String> {
    let root = root.canonicalize().map_err(|_| READ)?;
    if !root.is_dir() {
        return Err(READ.into());
    }
    let (branch, commit) = if working {
        commit_info(&root, "HEAD").unwrap_or_else(|_| ("local".into(), "folder".into()))
    } else {
        commit_info(&root, revision)?
    };
    let items = if working {
        working_tree(&root)?
    } else {
        committed(&root, &commit)?
    };
    Ok(Batch {
        repo: digest(&root.to_string_lossy()),
        branch,
        commit,
        working,
        files: items.files,
        skipped: items.skipped,
    })
}

pub fn handle(op: &str, data: Value) -> Result<Value, String> {
    if matches!(op, "events-open" | "lcov-open") {
        let picker = rfd::FileDialog::new();
        let picker = if op == "lcov-open" {
            picker.add_filter("LCOV", &["info", "lcov"])
        } else {
            picker.add_filter("OpenLark events", &["json"])
        };
        let Some(path) = picker.pick_file() else {
            return Ok(Value::Null);
        };
        if !path.symlink_metadata().is_ok_and(|m| m.is_file()) {
            return Err(READ.into());
        }
        let mut text = String::new();
        fs::File::open(path)
            .map_err(|_| READ)?
            .take(512 * 1024 + 1)
            .read_to_string(&mut text)
            .map_err(|_| READ)?;
        if text.len() > 512 * 1024 {
            return Err("File exceeds 512 KiB".into());
        }
        return Ok(Value::String(text));
    }
    if op == "events-save" {
        let text = data
            .as_str()
            .filter(|s| s.len() <= 512 * 1024)
            .ok_or(READ)?;
        let Some(path) = rfd::FileDialog::new()
            .set_file_name("openlark-events.json")
            .save_file()
        else {
            return Ok(Value::Null);
        };
        let mut tmp =
            tempfile::NamedTempFile::new_in(path.parent().ok_or(READ)?).map_err(|_| READ)?;
        tmp.write_all(text.as_bytes()).map_err(|_| READ)?;
        tmp.persist(path).map_err(|_| "Cannot save events")?;
        return Ok(Value::Bool(true));
    }
    if !matches!(op, "git" | "folder") {
        return Err("Unknown source action".into());
    }
    let Some(root) = rfd::FileDialog::new()
        .set_title("选择本地源码目录 · Local source folder")
        .pick_folder()
    else {
        return Ok(Value::Null);
    };
    let revision = data["revision"].as_str().unwrap_or("").trim();
    let batch = collect(&root, op == "folder", revision)?;
    serde_json::to_value(batch).map_err(|_| READ.into())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn selected_folder_ignores_private_paths_and_links() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        fs::write(root.join("app.ts"), "export const n=42").unwrap();
        fs::create_dir(root.join(".secrets")).unwrap();
        fs::write(root.join(".secrets/key.ts"), "private").unwrap();
        fs::write(root.join(".env"), "private").unwrap();
        #[cfg(unix)]
        std::os::unix::fs::symlink(root.join(".secrets/key.ts"), root.join("linked.ts")).unwrap();
        let batch = collect(root, true, "").unwrap();
        assert_eq!(batch.files.len(), 1);
        assert_eq!(batch.files[0].path, "app.ts");
        assert!(!serde_json::to_string(&batch).unwrap().contains("private"));
    }
    #[test]
    fn git_object_import_stays_on_committed_tree() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        for args in [
            vec!["init", "-q", "-b", "main"],
            vec!["config", "user.name", "OpenLark Test"],
            vec!["config", "user.email", "test@example.invalid"],
        ] {
            assert!(git(root).args(args).status().unwrap().success());
        }
        fs::write(root.join("lib.rs"), "fn saved() {}").unwrap();
        assert!(git(root)
            .args(["add", "lib.rs"])
            .status()
            .unwrap()
            .success());
        assert!(git(root)
            .args([
                "-c",
                "commit.gpgSign=false",
                "commit",
                "--no-verify",
                "-qm",
                "one"
            ])
            .status()
            .unwrap()
            .success());
        fs::write(root.join("lib.rs"), "fn modified() {}").unwrap();
        let committed = collect(root, false, "HEAD").unwrap();
        assert_eq!(committed.files[0].body, "fn saved() {}");
        assert_eq!(committed.branch, "main");
        assert!(!committed.working);
        assert!(object_id(&committed.commit));
        let current = collect(root, true, "").unwrap();
        assert_eq!(current.files[0].body, "fn modified() {}");
        assert!(current.working);
        assert_eq!(current.repo, committed.repo);
        assert!(collect(root, false, "--invalid").is_err());
    }
}
