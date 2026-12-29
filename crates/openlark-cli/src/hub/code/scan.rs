//! Only the caller chooses a root. Never interpret a tool argument as a path,
//! invoke Git, follow directory links, execute build scripts or persist files.
use crate::error::CliResult;
use openlark_core::hub::codegraph::{
    allowed, safe_segment, Source, MAX_FILE, MAX_FILES, MAX_TOTAL,
};
use std::{
    fs::{self, File, Metadata},
    io::Read,
    path::Path,
};

const DENIED: &str = "Choose a readable directory of public Rust or TypeScript source";
const LIMIT: &str = "Select a smaller public source tree (8 MiB, 1024 files, 8192 entries)";
const CHANGED: &str = "Source tree changed during indexing. Retry with a stable directory.";

fn linked(meta: &Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        if meta.file_attributes() & 0x400 != 0 {
            return true;
        }
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        if meta.is_file() && meta.nlink() != 1 {
            return true;
        }
    }
    meta.file_type().is_symlink()
}

fn same(a: &Metadata, b: &Metadata) -> bool {
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        if a.dev() != b.dev() || a.ino() != b.ino() {
            return false;
        }
    }
    a.len() == b.len() && a.modified().ok() == b.modified().ok()
}

fn sensitive(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    let normalized = lower.replace(['_', '-', '.'], "");
    [
        "credential",
        "password",
        "passwd",
        "passphrase",
        "apikey",
        "accesskey",
        "secret",
        "private",
        "keychain",
        "keyring",
        "keystore",
        "idrsa",
        "idssh",
        "ided25519",
        "bearer",
        "token",
        "sshkey",
        "authkey",
        "serviceaccount",
        "envlocal",
        "vault",
        "oauth",
        "dotenv",
    ]
    .iter()
    .any(|s| normalized.contains(s))
        || lower.split(['.', '_', '-']).any(|s| {
            matches!(
                s,
                "env"
                    | "creds"
                    | "keys"
                    | "key"
                    | "pem"
                    | "cert"
                    | "certs"
                    | "p12"
                    | "pfx"
                    | "ssh"
                    | "git"
                    | "hg"
                    | "svn"
                    | "cvs"
                    | "bzr"
            )
        })
}

// Conservative exclusion of the entire file, before parsing. Redacting only
// excerpts would still expose identifiers in graph relationships.
fn private_text(body: &str) -> bool {
    let text = body.to_ascii_lowercase();
    if text
        .chars()
        .any(|c| c.is_control() && !matches!(c, '\n' | '\r' | '\t'))
    {
        return true;
    }
    let compact = text.replace(['_', '-', ' '], "");
    [
        "privatekey",
        "apikey",
        "accesskey",
        "password",
        "passwd",
        "passphrase",
        "secret",
        "credential",
        "authorization:",
        "accesstoken",
        "authtoken",
        "refreshtoken",
        "clienttoken",
        "connectionstring",
    ]
    .iter()
    .any(|marker| compact.contains(marker))
        || [
            "-----begin ",
            "bearer ",
            "sk-",
            "ghp_",
            "gho_",
            "github_pat_",
            "xoxb-",
            "xoxp-",
            "akia",
            "ltai",
            "npm_",
            "glpat-",
        ]
        .iter()
        .any(|marker| text.contains(marker))
        || text.lines().any(|line| {
            let paired = line.contains(['=', ':']) && line.contains(['"', '\'', '`']);
            (paired
                && line
                    .split(|c: char| !c.is_ascii_alphanumeric())
                    .any(|t| matches!(t, "key" | "token" | "auth" | "pwd" | "creds")))
                || line
                    .split_once("://")
                    .is_some_and(|(_, rest)| rest.contains('@'))
        })
}

fn permitted(path: &str) -> bool {
    allowed(path)
        && path.rsplit('.').next().is_some_and(|suffix| {
            matches!(
                suffix.to_ascii_lowercase().as_str(),
                "rs" | "ts" | "tsx" | "mts" | "cts"
            )
        })
}
fn entry(root: &Path, path: &Path) -> CliResult<Metadata> {
    let meta = fs::symlink_metadata(path).map_err(|_| CHANGED)?;
    if linked(&meta) || !path.starts_with(root) || path.canonicalize().map_err(|_| CHANGED)? != path
    {
        return Err(CHANGED.into());
    }
    Ok(meta)
}

fn read(root: &Path, path: &Path, meta: &Metadata) -> CliResult<Option<String>> {
    let mut f = File::open(path).map_err(|_| DENIED)?;
    let opened = f.metadata().map_err(|_| CHANGED)?;
    if !opened.is_file()
        || linked(&opened)
        || !same(meta, &opened)
        || !same(&entry(root, path)?, &opened)
    {
        return Err(CHANGED.into());
    }
    let mut bytes = vec![];
    f.by_ref()
        .take(MAX_FILE as u64 + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| DENIED)?;
    if bytes.len() != meta.len() as usize || !same(&entry(root, path)?, &opened) {
        return Err(CHANGED.into());
    }
    Ok(String::from_utf8(bytes)
        .ok()
        .filter(|body| !private_text(body)))
}

pub(super) fn collect(root: &Path) -> CliResult<Vec<Source>> {
    let meta = fs::symlink_metadata(root).map_err(|_| DENIED)?;
    if linked(&meta) || !meta.is_dir() {
        return Err(DENIED.into());
    }
    let root = root.canonicalize().map_err(|_| DENIED)?;
    // Refuse filesystem roots and hidden/private roots even if selected by accident.
    let name = root.file_name().and_then(|v| v.to_str()).ok_or(DENIED)?;
    if !safe_segment(name) || sensitive(name) {
        return Err(DENIED.into());
    }
    let mut dirs = vec![(root.clone(), String::new(), 0)];
    let mut total = 0;
    let mut seen = 0;
    let mut files = Vec::new();
    while let Some((dir, prefix, depth)) = dirs.pop() {
        if depth > 32 {
            return Err(LIMIT.into());
        }
        entry(&root, &dir)?;
        for child in fs::read_dir(&dir).map_err(|_| DENIED)? {
            seen += 1;
            if seen > 8192 {
                return Err(LIMIT.into());
            }
            let child = child.map_err(|_| CHANGED)?;
            let Ok(name) = child.file_name().into_string() else {
                continue;
            };
            if !safe_segment(&name) || sensitive(&name) {
                continue;
            }
            let path = child.path();
            let rel = format!("{prefix}{name}");
            if rel.len() > 768 {
                continue;
            }
            let meta = fs::symlink_metadata(&path).map_err(|_| CHANGED)?;
            if linked(&meta) {
                continue;
            }
            if meta.is_dir() {
                dirs.push((path, format!("{rel}/"), depth + 1));
            } else if meta.is_file() && permitted(&rel) && meta.len() <= MAX_FILE as u64 {
                total += meta.len() as usize;
                if total > MAX_TOTAL || files.len() >= MAX_FILES {
                    return Err(LIMIT.into());
                }
                if let Some(body) = read(&root, &path, &meta)? {
                    files.push(Source { path: rel, body });
                }
            }
        }
    }
    if files.is_empty() {
        return Err(DENIED.into());
    }
    Ok(files)
}

/// The fixed report path cannot be redirected through tool arguments.
/// Its SF records are data only and never become filesystem calls.
pub(super) fn lcov(root: &Path) -> CliResult<String> {
    if linked(&fs::symlink_metadata(root).map_err(|_| DENIED)?) {
        return Err(DENIED.into());
    }
    let root = root.canonicalize().map_err(|_| DENIED)?;
    let path = root.join("lcov.info");
    let meta =
        entry(&root, &path).map_err(|_| "Select a source folder containing a local lcov.info")?;
    if !meta.is_file() || meta.len() > MAX_FILE as u64 {
        return Err("Invalid LCOV file or exceeded 512 KiB".into());
    }
    read(&root, &path, &meta)?.ok_or_else(|| "Invalid LCOV report".into())
}
