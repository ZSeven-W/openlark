//! Shared identity and navigation rules for the Web and native project surfaces.
use crate::{DocContent, DocMeta, WorkspaceSnapshot};
use std::collections::BTreeSet;

pub fn today() -> String {
    chrono::Local::now().format("%Y-%m-%d").to_string()
}

pub fn path(s: &WorkspaceSnapshot, id: u64) -> String {
    let mut names = Vec::new();
    let mut seen = BTreeSet::new();
    let mut current = Some(id);
    let mut space = None;
    while let Some(i) = current {
        let Some(doc) = s.docs.iter().find(|d| d.id == i && !d.trashed) else {
            return String::new();
        };
        if !seen.insert(i) || space.is_some_and(|v| v != doc.workspace_id) {
            return String::new();
        }
        space = Some(doc.workspace_id);
        names.push(doc.title.as_str());
        current = doc.parent_id;
    }
    names.reverse();
    names.join("/")
}

/// Numeric IDs cross JS and SQLite. In normal workspaces grow monotonically,
/// but a restored archive can already contain the highest exact JS integer.
pub fn next_id(s: &WorkspaceSnapshot) -> u64 {
    // A pinned project is a partial replica. Reserve the ID range occupied by
    // the full workspace, including documents not present on this device.
    let reserved = s
        .projects
        .get("continuity")
        .and_then(|info| info.get("pinMaxId"))
        .and_then(serde_json::Value::as_u64)
        .unwrap_or_default();
    let max = s
        .docs
        .iter()
        .map(|d| d.id)
        .max()
        .unwrap_or_default()
        .max(reserved);
    if max < 9_007_199_254_740_991 {
        return max + 1;
    }
    let used = s.docs.iter().map(|d| d.id).collect::<BTreeSet<_>>();
    (1..).find(|id| !used.contains(id)).unwrap()
}

pub fn add_item(s: &mut WorkspaceSnapshot, parent: Option<u64>, title: &str, kind: &str) -> u64 {
    let id = next_id(s);
    let folder = parent.and_then(|i| {
        s.docs
            .iter()
            .find(|d| d.id == i && d.kind == "folder" && !d.trashed)
    });
    let date = today();
    s.docs.push(DocMeta {
        id,
        workspace_id: folder
            .map(|d| d.workspace_id)
            .or_else(|| s.workspaces.first().map(|w| w.id))
            .unwrap_or(1),
        parent_id: folder.map(|d| d.id),
        title: title.to_owned(),
        kind: kind.to_owned(),
        icon: String::new(),
        creator_name: s.user.name.clone(),
        location: folder
            .map(|d| d.title.clone())
            .or_else(|| s.workspaces.first().map(|w| w.name.clone()))
            .unwrap_or_default(),
        pinned: false,
        starred: false,
        trashed: false,
        deleted_at: None,
        created_at: date.clone(),
        updated_at: date,
    });
    id
}

pub fn add_note(
    s: &mut WorkspaceSnapshot,
    parent: Option<u64>,
    title: &str,
    markdown: &str,
) -> u64 {
    let id = add_item(s, parent, title, "doc");
    s.doc_contents.push(DocContent {
        doc_id: id,
        markdown: markdown.into(),
        callout: None,
        revision: 1,
        comments: vec![],
    });
    id
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cloud_changes::{reconcile, Delta};
    use serde_json::json;
    fn workspace() -> WorkspaceSnapshot {
        crate::hosted::workspace(None, "Tester".into(), "2026-01-01".into())
    }
    #[test]
    fn archive_and_incremental_save_preserve_project_data() {
        let s = workspace();
        let mut legacy = serde_json::to_value(&s).unwrap();
        legacy.as_object_mut().unwrap().remove("projects");
        assert_eq!(s, serde_json::from_value(legacy).unwrap());
        let mut mine = s.clone();
        mine.projects
            .insert("knowledge".into(), json!({"query":"hello"}));
        assert_eq!(Delta::between(1, &s, &mine).apply(s.clone()).unwrap(), mine);
        let mut other = s.clone();
        other.projects.insert("formats".into(), json!({"items":3}));
        assert_eq!(
            reconcile(&s, &mine, &other)
                .unwrap()
                .snapshot
                .projects
                .len(),
            2
        );
        other
            .projects
            .insert("knowledge".into(), json!({"query":"conflict"}));
        assert!(reconcile(&s, &mine, &other).is_none());
    }
    #[test]
    fn pinned_creations_do_not_reuse_ids_outside_the_pin() {
        let mut pinned = workspace();
        add_note(&mut pinned, None, "In scope", "A");
        pinned
            .projects
            .insert("continuity".to_string(), json!({"pinMaxId":528}));
        assert_eq!(add_note(&mut pinned, None, "Offline", "B"), 529);
    }
    #[test]
    fn invalid_ancestors_are_not_linkable() {
        let mut s = workspace();
        let p = add_item(&mut s, None, "A", "folder");
        let id = add_note(&mut s, Some(p), "B", "body");
        assert_eq!(path(&s, id), "A/B");
        s.docs[0].parent_id = Some(p);
        assert_eq!(path(&s, id), "");
        s.docs[0].parent_id = None;
        s.docs[0].trashed = true;
        assert_eq!(path(&s, id), "");
    }
}
