//! Data-only recovery. Nothing in a migration pack may grant access on the destination.
mod conflicts;
mod restore;
use crate::{AttachmentMeta, WorkspaceSnapshot};
pub use conflicts::{compare, Conflict};
pub use restore::{
    apply, apply_in, preview, preview_in, reset_grants, rewrite_urls, source_index, sources, Plan,
    RestoreMode,
};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

pub const MIB: u64 = 1_048_576;
pub const MAX_WORKSPACE: u64 = 64 * MIB;
pub const MAX_ATTACHMENT: u64 = 20 * MIB;
pub const MAX_TOTAL: u64 = 1024 * MIB;
const MAX_ID: u64 = 9_007_199_254_740_991;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct FileItem {
    pub name: String,
    pub size: u64,
    pub sha256: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Inspection {
    pub snapshot: WorkspaceSnapshot,
    pub files: Vec<FileItem>,
    pub fingerprint: String,
    pub used: u64,
    pub limit: u64,
    pub revision: u64,
}

pub fn file_bytes(files: &[FileItem]) -> Result<u64, String> {
    if files.len() > 100_000 {
        return Err("Too many attachments".into());
    }
    let mut bytes = 0;
    for file in files {
        if file.name.trim().is_empty()
            || file.name.trim() != file.name
            || file.name.len() > 768
            || matches!(file.name.as_str(), "." | "..")
            || file.name.contains(['/', '\\'])
            || file.name.chars().any(char::is_control)
            || !(1..=MAX_ATTACHMENT).contains(&file.size)
            || file.sha256.len() != 64
            || !file.sha256.bytes().all(|b| b.is_ascii_hexdigit())
        {
            return Err("Invalid attachment, filename or size (20 MiB maximum)".into());
        }
        bytes += file.size;
    }
    if bytes > MAX_TOTAL {
        return Err("Attachments exceed 1 GiB".into());
    }
    Ok(bytes)
}

/// A project is a selected document/folder and its descendants. Dangling
/// or cyclic parents are invalid; never expand one selection into unrelated data.
pub fn selection(s: &WorkspaceSnapshot, root: Option<u64>) -> Result<BTreeSet<u64>, String> {
    let mut children = BTreeMap::<u64, Vec<u64>>::new();
    let mut seen = BTreeSet::new();
    for d in &s.docs {
        if !(1..MAX_ID).contains(&d.id) || !seen.insert(d.id) {
            return Err("Invalid or repeated document identifier".into());
        }
        if !d.trashed {
            children
                .entry(d.parent_id.unwrap_or(0))
                .or_default()
                .push(d.id);
        }
    }
    let mut live = BTreeSet::new();
    let mut pending = if let Some(id) = root {
        if !s.docs.iter().any(|d| d.id == id && !d.trashed) {
            return Err("Project no longer exists".into());
        }
        vec![id]
    } else {
        children.get(&0).cloned().unwrap_or_default()
    };
    while let Some(id) = pending.pop() {
        if !live.insert(id) {
            return Err("Cyclic folder relationship".into());
        }
        if let Some(rows) = children.get(&id) {
            pending.extend(rows)
        }
    }
    if root.is_none() && live.len() != s.docs.iter().filter(|d| !d.trashed).count() {
        return Err("Unresolvable parent folder".into());
    }
    Ok(live)
}

pub fn validate(s: &WorkspaceSnapshot) -> Result<(), String> {
    let mut spaces = BTreeSet::new();
    if s.user.id != 1
        || s.workspaces.is_empty()
        || s.workspaces
            .iter()
            .any(|w| w.owner_id != 1 || w.id == 0 || w.id >= MAX_ID || !spaces.insert(w.id))
    {
        return Err("Only workspaces belonging to the exporting owner can be transferred".into());
    }
    let docs = s.docs.iter().map(|d| (d.id, d)).collect::<BTreeMap<_, _>>();
    for d in &s.docs {
        if !spaces.contains(&d.workspace_id)
            || d.parent_id.is_some_and(|parent| {
                docs.get(&parent)
                    .is_none_or(|p| p.workspace_id != d.workspace_id || p.kind != "folder")
            })
        {
            return Err("Foreign workspace or invalid parent".into());
        }
    }
    selection(s, None)?;
    macro_rules! rows {
        ($column:ident) => {{
            let mut used = BTreeSet::new();
            if s.$column
                .iter()
                .any(|r| !docs.contains_key(&r.doc_id) || !used.insert(r.doc_id))
            {
                return Err(concat!("Invalid content references: ", stringify!($column)).into());
            }
        }};
    }
    rows!(doc_contents);
    rows!(sheets);
    rows!(bases);
    rows!(slides);
    rows!(boards);
    if serde_json::to_vec(s).map_err(|_| "Invalid data")?.len() as u64 > MAX_WORKSPACE {
        return Err("Snapshot exceeds 64 MiB".into());
    }
    Ok(())
}

/// Local offline packages contain only explicitly selected data and links
/// whose endpoints are both selected. Project state never carries credentials.
pub fn project(s: &WorkspaceSnapshot, root: u64) -> Result<WorkspaceSnapshot, String> {
    let ids = selection(s, Some(root))?;
    let root_doc = s
        .docs
        .iter()
        .find(|d| d.id == root)
        .ok_or("Missing project")?;
    let owner = s
        .workspaces
        .iter()
        .find(|w| w.id == root_doc.workspace_id && w.owner_id == s.user.id)
        .ok_or("Only pin a project from your own workspace")?;
    let mut out = crate::hosted::workspace(None, s.user.name.clone(), s.user.created_at.clone());
    out.workspaces = vec![owner.clone()];
    out.projects.insert("continuity".into(),serde_json::json!({
        "pinMaxId":s.docs.iter().map(|d|d.id).max().unwrap_or(0),"pinRoot":root,"pinParent":root_doc.parent_id
    }));
    out.docs = s
        .docs
        .iter()
        .filter(|d| ids.contains(&d.id))
        .cloned()
        .collect();
    for d in &mut out.docs {
        if d.id == root {
            d.parent_id = None
        }
    }
    macro_rules! keep {
        ($column:ident) => {
            out.$column = s
                .$column
                .iter()
                .filter(|r| ids.contains(&r.doc_id))
                .cloned()
                .collect();
        };
    }
    keep!(doc_contents);
    keep!(sheets);
    keep!(bases);
    keep!(slides);
    keep!(boards);
    keep!(attachments);
    let mapping = ids.iter().map(|&n| (n, n)).collect();
    if let Some(catalog) = crate::formats::subset(s, &mapping) {
        crate::formats::merge(&mut out, catalog)?;
    }
    if let Some(rows) = crate::references::subset(s, &mapping) {
        out.projects.insert("references".into(), rows);
    }
    validate(&out)?;
    Ok(out)
}

fn link_id(a: &AttachmentMeta) -> Option<&str> {
    let id = a.url.strip_prefix("/api/cloud/files/")?;
    if id.len() == 36 && id.bytes().all(|b| b.is_ascii_hexdigit() || b == b'-') {
        Some(id)
    } else {
        None
    }
}

pub fn attachment_ids(s: &WorkspaceSnapshot) -> BTreeSet<String> {
    let mut ids = s
        .attachments
        .iter()
        .filter_map(link_id)
        .map(str::to_owned)
        .collect::<BTreeSet<_>>();
    let re = regex::Regex::new(r"/api/cloud/files/([A-Fa-f0-9-]{36})")
        .expect("valid attachment pattern");
    for d in &s.doc_contents {
        for m in re.captures_iter(&d.markdown) {
            ids.insert(m[1].to_lowercase());
        }
    }
    ids
}

pub fn signature(s: &WorkspaceSnapshot) -> String {
    use sha2::{Digest, Sha256};
    format!(
        "{:x}",
        Sha256::digest(serde_json::to_vec(s).unwrap_or_default())
    )
}

#[cfg(test)]
mod tests;
