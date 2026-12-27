use super::*;
use openlark_ooxml::zip::{list_zip_with_limit, read_zip_entry};

pub const MAX_FILE: usize = 20 * 1024 * 1024;
pub const MAX_ARCHIVE: usize = 64 * 1024 * 1024;
pub const MAX_FILES: usize = 4096;

/// Paths are always relative to the selected root. No drive letters or absolute paths.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SourceFile {
    pub path: String,
    #[serde(with = "encoded")]
    pub data: Vec<u8>,
}

mod encoded {
    use super::*;
    pub fn serialize<S: serde::Serializer>(v: &[u8], s: S) -> Result<S::Ok, S::Error> {
        s.serialize_str(&STANDARD.encode(v))
    }
    pub fn deserialize<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Vec<u8>, D::Error> {
        let data = String::deserialize(d)?;
        if data.len() > MAX_ARCHIVE.div_ceil(3) * 4 {
            return Err(serde::de::Error::custom("Oversized file"));
        }
        STANDARD.decode(data).map_err(serde::de::Error::custom)
    }
}
pub(super) fn safe(path: &str) -> bool {
    !path.is_empty()
        && path.len() <= 4096
        && !path.starts_with('/')
        && path.split('/').count() <= 96
        && path.split('/').all(|part| {
            !part.is_empty()
                && part.len() <= 255
                && !part.starts_with('.')
                && part != "__MACOSX"
                && !part.ends_with([' ', '.'])
                && !part
                    .chars()
                    .any(|c| c.is_control() || "\\:*?\"<>|".contains(c))
                && !matches!(
                    part.split('.')
                        .next()
                        .unwrap_or_default()
                        .to_ascii_uppercase()
                        .as_str(),
                    "NUL"
                        | "AUX"
                        | "CON"
                        | "PRN"
                        | "LPT1"
                        | "LPT2"
                        | "LPT3"
                        | "LPT4"
                        | "LPT5"
                        | "LPT6"
                        | "LPT7"
                        | "LPT8"
                        | "LPT9"
                        | "COM1"
                        | "COM2"
                        | "COM3"
                        | "COM4"
                        | "COM5"
                        | "COM6"
                        | "COM7"
                        | "COM8"
                        | "COM9"
                )
        })
}
pub(super) fn hidden(path: &str) -> bool {
    path.split('/').any(|component| {
        component == "__MACOSX" || (component.starts_with('.') && !matches!(component, "." | ".."))
    })
}

/// Decode percent escapes before resolving dot segments. Never fetch a URL.
pub fn resolve_path(from: &str, href: &str) -> Option<String> {
    let raw = href
        .trim()
        .trim_start_matches('<')
        .trim_end_matches('>')
        .split(['#', '?'])
        .next()?;
    let decoded = urlencoding::decode(raw).ok()?;
    if decoded.is_empty() || decoded.starts_with('/') {
        return None;
    }
    let mut parts: Vec<_> = split(from).0.split('/').filter(|v| !v.is_empty()).collect();
    for part in decoded.split('/') {
        match part {
            "" => return None,
            "." => (),
            ".." => {
                parts.pop()?;
            }
            name => parts.push(name),
        }
    }
    let path = parts.join("/");
    safe(&path).then_some(path)
}

pub fn unpack_zip(bytes: &[u8]) -> Result<Vec<SourceFile>, String> {
    let mut errors = Vec::new();
    let files = unpack_review(bytes, &mut errors)?;
    if let Some((path, reason)) = errors.first() {
        return Err(format!("{path}: {reason}"));
    }
    Ok(files)
}

/// Keep structurally valid, bounded siblings when a single file is too large,
/// corrupt or unreadable. Invalid archive topology remains a hard failure.
pub(super) fn unpack_review(
    bytes: &[u8],
    issues: &mut Vec<(String, String)>,
) -> Result<Vec<SourceFile>, String> {
    if bytes.len() > MAX_ARCHIVE {
        return Err("Archive exceeds 64 MiB".into());
    }
    let entries = list_zip_with_limit(bytes, MAX_FILES).map_err(|e| e.to_string())?;
    let mut names = BTreeSet::new();
    let mut total = 0usize;
    let mut files = Vec::new();
    for entry in entries {
        let path = entry.name.as_str();
        if path.ends_with('/') || hidden(path) {
            continue;
        }
        if !safe(path) || path.contains('\u{fffd}') {
            return Err("Unsafe or undecodable ZIP entry name".into());
        }
        if !names.insert(path.to_lowercase()) {
            return Err(format!("Ambiguous ZIP path: {path}"));
        }
        let size = entry.size as usize;
        total = total.checked_add(size).ok_or("Archive too large")?;
        if total > MAX_ARCHIVE {
            return Err("Expanded archive exceeds 64 MiB".into());
        }
        if size > MAX_FILE {
            issues.push((path.into(), "File exceeds 20 MiB".into()));
            continue;
        }
        let data = match read_zip_entry(bytes, &entry, size.max(1)) {
            Ok(data) if data.len() == size => data,
            Ok(_) => {
                issues.push((path.into(), "Incorrect ZIP entry length".into()));
                continue;
            }
            Err(error) => {
                issues.push((path.into(), error.to_string()));
                continue;
            }
        };
        files.push(SourceFile {
            path: path.to_owned(),
            data,
        });
    }
    Ok(files)
}

pub(super) fn source_path(s: &WorkspaceSnapshot, id: u64) -> Option<&str> {
    s.docs.iter().find(|d| d.id == id && !d.trashed)?;
    s.projects
        .get(KEY)?
        .get("items")?
        .get(id.to_string())?
        .get("path")?
        .as_str()
}

/// Resolves local, explicitly imported assets only. No automatic network I/O.
pub fn resource_uri<'a>(
    s: &'a WorkspaceSnapshot,
    doc_id: u64,
    url: &str,
) -> Option<(&'a str, &'a str)> {
    let path = resolve_path(source_path(s, doc_id)?, url)?;
    let v = s.projects.get(KEY)?;
    let digest = v.get("assets")?.get(&path)?.as_str()?;
    let data = v.get("blobs")?.get(digest)?.as_str()?;
    (data.len() <= MAX_FILE.div_ceil(3) * 4).then_some((digest, data))
}
pub fn resource(s: &WorkspaceSnapshot, doc_id: u64, url: &str) -> Option<Vec<u8>> {
    let (digest, encoded) = resource_uri(s, doc_id, url)?;
    let bytes = STANDARD.decode(encoded).ok()?;
    (bytes.len() <= MAX_FILE && hash(&bytes) == digest).then_some(bytes)
}
