//! Scoped catalog transfer shared by offline projects and selective restore.
use super::*;
use serde_json::Value;

/// Return only approved live documents and their still-referenced images.
/// A pin has its own document identifiers; neither global undo nor dangling
/// asset paths belong to that new scope.
pub fn subset(s: &WorkspaceSnapshot, map: &BTreeMap<u64, u64>) -> Option<Value> {
    let mut catalog = Catalog::read(s).ok()?;
    catalog
        .items
        .retain(|id, _| map.contains_key(id) && !crate::project::path(s, *id).is_empty());
    if catalog.items.is_empty() {
        return None;
    }
    let live = export::referenced(s, &catalog, &catalog.items.keys().copied().collect());
    catalog
        .assets
        .retain(|p, _| live.contains(p) && files::safe(p));
    let keep: BTreeSet<_> = catalog.assets.values().collect();
    catalog.blobs.retain(|h, _| keep.contains(h));
    catalog.items = catalog
        .items
        .into_iter()
        .map(|(id, v)| (map[&id], v))
        .collect();
    catalog.latest = None;
    serde_json::to_value(catalog).ok()
}

/// Merge checked records into a staged workspace. A path with different bytes
/// must be reconciled before any write, including in replacement restores.
pub fn merge(dest: &mut WorkspaceSnapshot, catalog: Value) -> Result<(), String> {
    let incoming: Catalog =
        serde_json::from_value(catalog).map_err(|_| "Invalid attachment catalog")?;
    let mut target = Catalog::read(dest)?;
    for (&id, item) in &incoming.items {
        if !files::safe(&item.path) || crate::project::path(dest, id).is_empty() {
            return Err("Referenced document unavailable".into());
        }
        if let Some(old) = target.items.get(&id) {
            if old.path != item.path || old.digest != item.digest {
                return Err("Restore target has different document metadata".into());
            }
        }
    }
    let live = export::referenced(dest, &incoming, &incoming.items.keys().copied().collect());
    for (name, digest) in &incoming.assets {
        if !files::safe(name) || !live.contains(name) {
            return Err("Unreferenced image in transfer".into());
        }
        if target.assets.get(name).is_some_and(|d| d != digest) {
            return Err(format!("Attachment conflict: {name}"));
        }
        let value = incoming
            .blobs
            .get(digest)
            .ok_or("Referenced attachment unavailable")?;
        if value.len() > MAX_FILE.div_ceil(3) * 4 {
            return Err("Oversized attachment".into());
        }
        let bytes = STANDARD.decode(value).map_err(|_| "Invalid attachment")?;
        if bytes.len() > MAX_FILE || hash(&bytes) != *digest {
            return Err("Attachment checksum mismatch".into());
        }
        target.blobs.insert(digest.clone(), value.clone());
        target.assets.insert(name.clone(), digest.clone());
    }
    target.items.extend(incoming.items);
    target.write(dest)
}
