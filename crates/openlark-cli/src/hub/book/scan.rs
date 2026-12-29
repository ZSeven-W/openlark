//! Crawl only regular files. Selectors filter names obtained from read_dir,
//! never construct paths. Keep imported originals out of the resulting snapshot.
use crate::error::CliResult;
use openlark_core::{
    formats::SourceFile,
    hosted,
    hub::{digest, notebooks as nb},
    noema, project, WorkspaceSnapshot,
};
use std::{
    fs::{self, Metadata, OpenOptions},
    io::Read,
    path::{Component, Path, PathBuf},
};

const ENTRIES: usize = 8192;
const MAX_FILES: usize = 256;
const MAX_BYTES: u64 = 12 * 1024 * 1024;
const MAX_FILE: u64 = 6 * 1024 * 1024;

fn link_or_hidden(m: &Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        // Hidden, system, or any reparse point, including directory junctions.
        if m.file_attributes() & (0x2 | 0x4 | 0x400) != 0 {
            return true;
        }
    }
    m.file_type().is_symlink()
}

fn sensitive_name(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    let normalized = lower.replace(['.', '-', '_'], "");
    name.trim().is_empty()
        || name.starts_with('.')
        || name.contains(['\\', ':'])
        || name.chars().any(char::is_control)
        || matches!(
            lower.as_str(),
            "target"
                | "node_modules"
                | "__macosx"
                | "vendor"
                | "dist"
                | "build"
                | "secrets"
                | "private"
                | "ssh"
                | "keys"
                | "vault"
        )
        || [
            "credential",
            "password",
            "passwd",
            "passphrase",
            "secret",
            "idrsa",
            "ided25519",
            "token",
            "apikey",
            "privatekey",
            "accesskey",
            "keychain",
            "keystore",
            "keyring",
            "serviceaccount",
            "密钥",
            "密码",
            "凭据",
        ]
        .iter()
        .any(|needle| normalized.contains(needle))
        || lower.split(['.', '-', '_']).any(|p| {
            matches!(
                p,
                "env"
                    | "creds"
                    | "pem"
                    | "p12"
                    | "pfx"
                    | "key"
                    | "vault"
                    | "oauth"
                    | "keys"
                    | "ssh"
            )
        })
        || noema::contains_secret_token(name)
}

pub(crate) fn checked_root(root: &Path) -> CliResult<PathBuf> {
    if root.as_os_str().is_empty() || root.components().any(|p| p == Component::ParentDir) {
        return Err("Choose a project directory without parent traversal".into());
    }
    let path = std::path::absolute(root)?;
    let mut part = PathBuf::new();
    for component in path.components() {
        part.push(component.as_os_str());
        if let Component::Normal(name) = component {
            let meta = fs::symlink_metadata(&part)?;
            if !meta.is_dir() || link_or_hidden(&meta) || name.to_string_lossy().starts_with('.') {
                return Err("Choose a visible project directory without links".into());
            }
        }
    }
    let canonical = part.canonicalize()?;
    if canonical.parent().is_none()
        || canonical
            .file_name()
            .and_then(|v| v.to_str())
            .is_none_or(sensitive_name)
    {
        return Err("Choose a dedicated project directory".into());
    }
    Ok(canonical)
}

fn under(path: &str, parent: &str) -> bool {
    path == parent
        || path
            .strip_prefix(parent)
            .is_some_and(|s| s.starts_with('/'))
}

fn eligible(path: &str, folder: bool, sources: &[String], exclude: &[String]) -> bool {
    !exclude.iter().any(|p| under(path, p))
        && (sources.is_empty()
            || sources
                .iter()
                .any(|p| under(path, p) || (folder && under(p, path))))
}

fn supported(path: &str) -> bool {
    path.rsplit_once('.').is_some_and(|(_, ext)| {
        matches!(
            ext.to_ascii_lowercase().as_str(),
            "md" | "markdown" | "txt" | "pdf" | "vtt" | "srt" | "csv" | "tsv" | "html" | "htm"
        )
    })
}

// Apply both to plain text inputs and decoded passages, including compressed PDFs.
fn secret(body: &str) -> bool {
    if noema::contains_secret_material(body) {
        return true;
    }
    let lower = body.to_ascii_lowercase();
    if [
        "private key-----",
        "bearer ",
        "authorization:",
        "authorization=",
        "github_pat_",
        "xoxb-",
        "xoxp-",
        "ltai5",
        "ghp_",
        "sk-proj-",
        "-----begin pgp private",
    ]
    .iter()
    .any(|s| lower.contains(s))
    {
        return true;
    }
    lower.lines().any(|line| {
        if line.split_whitespace().any(|part| {
            part.split_once("://").is_some_and(|(_, authority)| {
                authority.split('/').next().is_some_and(|v| v.contains('@'))
            })
        }) {
            return true;
        }
        let compact = line.replace([' ', '\t', '-', '_', '"', '\'', '*', '`'], "");
        [
            "password",
            "passwd",
            "secret",
            "token",
            "apikey",
            "accesskey",
            "privatekey",
            "clientsecret",
            "credential",
            "authorization",
            "cookie",
            "密钥",
            "密码",
            "令牌",
        ]
        .iter()
        .any(|k| {
            compact
                .match_indices(k)
                .any(|(at, _)| compact[at + k.len()..].starts_with([':', '=', '：', ',', '|']))
        })
    })
}

fn regular(meta: &Metadata) -> bool {
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        if meta.nlink() != 1 {
            return false;
        }
    }
    meta.is_file() && !link_or_hidden(meta)
}

fn read_file(path: &Path, expected: &Metadata) -> CliResult<Vec<u8>> {
    // Reject a swapped leaf before opening and verify the opened file identity
    // before consuming bytes. O_NONBLOCK also prevents a substituted FIFO hang.
    if path.canonicalize()? != path {
        return Err("Selected document moved".into());
    }
    let mut options = OpenOptions::new();
    options.read(true);
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    {
        use std::os::unix::fs::OpenOptionsExt;
        #[cfg(target_os = "linux")]
        options.custom_flags(0x20000 | 0x800); // O_NOFOLLOW | O_NONBLOCK
        #[cfg(target_os = "macos")]
        options.custom_flags(0x100 | 0x4);
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        options.custom_flags(0x0020_0000); // FILE_FLAG_OPEN_REPARSE_POINT
    }
    let file = options.open(path)?;
    let actual = file.metadata()?;
    if !regular(&actual)
        || actual.len() != expected.len()
        || expected.modified().ok() != actual.modified().ok()
        || path.canonicalize()? != path
    {
        return Err("Selected document changed".into());
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        if (actual.dev(), actual.ino()) != (expected.dev(), expected.ino()) {
            return Err("Selected document was replaced".into());
        }
    }
    let mut data = Vec::new();
    file.take(actual.len() + 1).read_to_end(&mut data)?;
    if data.len() as u64 != actual.len() {
        return Err("Document changed during indexing".into());
    }
    Ok(data)
}

fn scan(root: &Path, sources: &[String], exclude: &[String]) -> CliResult<Vec<SourceFile>> {
    if sources.len() > 64
        || exclude.len() > 64
        || sources
            .iter()
            .chain(exclude)
            .any(|p| p.len() > 512 || p.split('/').any(sensitive_name))
    {
        return Err("Use up to 64 visible relative names per filter".into());
    }
    let mut files = vec![];
    let mut bytes = 0;
    let mut count = 0;
    let mut visited = 0;
    let mut pending = vec![(root.to_path_buf(), String::new(), 0)];
    while let Some((dir, prefix, depth)) = pending.pop() {
        if depth > 16
            || dir.canonicalize()? != dir
            || !dir.starts_with(root)
            || link_or_hidden(&dir.symlink_metadata()?)
        {
            return Err("Check notebook depth and directory permissions".into());
        }
        for entry in dir.read_dir()? {
            visited += 1;
            if visited > ENTRIES {
                return Err("Select a smaller notebook folder (8192 entries maximum)".into());
            }
            let entry = entry?;
            let os = entry.file_name();
            let Some(name) = os.to_str() else { continue };
            if sensitive_name(name) {
                continue;
            }
            let rel = format!("{prefix}{name}");
            let kind = entry.file_type()?;
            if rel.len() > 512
                || kind.is_symlink()
                || !eligible(&rel, kind.is_dir(), sources, exclude)
            {
                continue;
            }
            let meta = entry.metadata()?;
            if link_or_hidden(&meta) {
                continue;
            }
            if meta.is_dir() {
                pending.push((entry.path(), format!("{rel}/"), depth + 1));
            } else if supported(&rel) && regular(&meta) {
                count += 1;
                if count > MAX_FILES || meta.len() > MAX_FILE || bytes + meta.len() > MAX_BYTES {
                    return Err("Limit indexing to 256 files, 6 MiB each and 12 MiB total".into());
                }
                bytes += meta.len();
                let data = read_file(&entry.path(), &meta)?;
                if let Ok(text) = std::str::from_utf8(&data) {
                    if secret(text) {
                        continue;
                    }
                } else if !rel.to_ascii_lowercase().ends_with(".pdf") {
                    continue;
                }
                files.push(SourceFile { path: rel, data });
            }
        }
    }
    files.sort_by(|a, b| a.path.cmp(&b.path));
    Ok(files)
}

pub(super) fn index(
    root: &Path,
    sources: &[String],
    exclude: &[String],
) -> CliResult<(WorkspaceSnapshot, String)> {
    let root = checked_root(root)?;
    let files = scan(&root, sources, exclude)?;
    let key = format!(
        "local-{}",
        digest(root.to_str().ok_or("Use a UTF-8 notebook root")?)
    );
    let mut s = hosted::workspace(None, "Local".into(), project::today());
    let mut lib = nb::Library::default();
    lib.books.push(nb::Book {
        id: key.clone(),
        name: "Local".into(),
        scope: "private".into(),
        ..Default::default()
    });
    lib.write(&mut s, 1)?;
    if !files.is_empty() {
        let mut task = nb::ImportTask::begin(&s, 1, &key, files)?;
        while !task.advance() {}
        task.commit(&mut s, None)?;
        s.projects.remove("hub:1:notebookfiles");
        let mut lib = nb::Library::read(&s, 1);
        lib.get_mut(&key)?.sources.retain(|src| {
            src.revisions.iter().all(|ed| {
                let passages = ed.rows.iter().map(|r| r.text.as_str()).collect::<Vec<_>>();
                !secret(&passages.join("\n")) && !secret(&passages.concat())
            })
        });
        lib.write(&mut s, 1)?;
    }
    Ok((s, key))
}
