//! Revision-bound updates. Unchanged documents never go over the wire.
use crate::model::WorkspaceSnapshot;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet};

const KINDS: [&str; 6] = ["docs", "docContents", "sheets", "bases", "slides", "boards"];
fn key(k: &str) -> &str {
    if k == "docs" {
        "id"
    } else {
        "docId"
    }
}
fn index(list: &Value, k: &str) -> Option<BTreeMap<u64, Value>> {
    let mut map = BTreeMap::new();
    for item in list.as_array()? {
        if map.insert(item[key(k)].as_u64()?, item.clone()).is_some() {
            return None;
        }
    }
    Some(map)
}

#[derive(Serialize, Deserialize, Debug, Default)]
#[serde(deny_unknown_fields)]
pub struct Delta {
    pub revision: u64,
    #[serde(default)]
    pub fields: BTreeMap<String, Value>,
    #[serde(default)]
    pub rows: BTreeMap<String, Vec<Value>>,
    #[serde(default)]
    pub order: BTreeMap<String, Vec<u64>>,
}
impl Delta {
    pub fn between(revision: u64, base: &WorkspaceSnapshot, current: &WorkspaceSnapshot) -> Self {
        let mut d = Self {
            revision,
            ..Self::default()
        };
        macro_rules! rows {
            ($field:ident,$name:literal,$id:ident) => {{
                if base.$field != current.$field {
                    let old: BTreeMap<_, _> = base.$field.iter().map(|r| (r.$id, r)).collect();
                    if !base
                        .$field
                        .iter()
                        .map(|r| r.$id)
                        .eq(current.$field.iter().map(|r| r.$id))
                    {
                        d.order
                            .insert($name.into(), current.$field.iter().map(|r| r.$id).collect());
                    }
                    let changes = current
                        .$field
                        .iter()
                        .filter(|r| old.get(&r.$id) != Some(r))
                        .map(|r| json!(r))
                        .collect();
                    d.rows.insert($name.into(), changes);
                }
            }};
        }
        rows!(docs, "docs", id);
        rows!(doc_contents, "docContents", doc_id);
        rows!(sheets, "sheets", doc_id);
        rows!(bases, "bases", doc_id);
        rows!(slides, "slides", doc_id);
        rows!(boards, "boards", doc_id);
        macro_rules! field {
            ($f:ident,$k:literal) => {
                if base.$f != current.$f {
                    d.fields.insert($k.into(), json!(current.$f));
                }
            };
        }
        field!(projects, "projects");
        field!(visits, "visits");
        field!(user, "user");
        field!(workspaces, "workspaces");
        field!(collaborators, "collaborators");
        field!(wiki_spaces, "wikiSpaces");
        field!(org_members, "orgMembers");
        field!(channels, "channels");
        field!(messages, "messages");
        field!(notifications, "notifications");
        field!(ai_turns, "aiTurns");
        field!(attachments, "attachments");
        field!(noema, "noema");
        d
    }

    pub fn apply(self, base: WorkspaceSnapshot) -> Option<WorkspaceSnapshot> {
        let mut next = serde_json::to_value(base).ok()?;
        for (k, v) in self.fields {
            if KINDS.contains(&k.as_str()) || (k != "visits" && next.get(&k).is_none()) {
                return None;
            }
            next[k] = v;
        }
        if self.order.keys().any(|k| !self.rows.contains_key(k)) {
            return None;
        }
        for (k, changes) in self.rows {
            if !KINDS.contains(&k.as_str()) {
                return None;
            }
            let mut entries = index(&next[&k], &k)?;
            for item in changes {
                entries.insert(item[key(&k)].as_u64()?, item);
            }
            let ids = if let Some(order) = self.order.get(&k) {
                order.clone()
            } else {
                next[&k]
                    .as_array()?
                    .iter()
                    .map(|r| r[key(&k)].as_u64())
                    .collect::<Option<_>>()?
            };
            next[k] = Value::Array(
                ids.iter()
                    .map(|id| entries.remove(id))
                    .collect::<Option<_>>()?,
            );
        }
        serde_json::from_value(next).ok()
    }
}

pub struct Merge {
    pub snapshot: WorkspaceSnapshot,
    pub copies: BTreeMap<u64, u64>,
}

fn choose<'a>(
    old: Option<&Value>,
    mine: Option<&'a Value>,
    other: Option<&'a Value>,
) -> Option<Option<&'a Value>> {
    if mine == old {
        Some(other)
    } else if other == old || mine == other {
        Some(mine)
    } else {
        None
    }
}

fn record(v: &Value, id: u64) -> Option<serde_json::Map<String, Value>> {
    let mut result = serde_json::Map::new();
    for k in KINDS {
        if let Some(r) = v[k]
            .as_array()?
            .iter()
            .find(|x| x[key(k)].as_u64() == Some(id))
        {
            result.insert(k.into(), r.clone());
        }
    }
    Some(result)
}

fn combine(old: &Value, local: &Value, remote: &Value) -> Option<Value> {
    if let Some(v) = choose(Some(old), Some(local), Some(remote)) {
        return v.cloned();
    }
    let meta = local["docs"].as_object()?;
    if !old["docs"].is_object()
        || !remote["docs"].is_object()
        || local["docs"]["trashed"] != remote["docs"]["trashed"]
    {
        return None;
    }
    let mut out = remote.clone();
    for k in meta.keys() {
        if k == "updatedAt" {
            continue;
        }
        out["docs"][k] = choose(
            old["docs"].get(k),
            local["docs"].get(k),
            remote["docs"].get(k),
        )??
        .clone();
    }
    for k in &KINDS[1..] {
        if let Some(row) = choose(old.get(*k), local.get(*k), remote.get(*k))? {
            out[*k] = row.clone();
        }
    }
    Some(out)
}

/// Use the server's identity for the original. A concurrent edit of the same
/// document gets its own local copy, never inheriting the original share token.
pub fn reconcile(
    base: &WorkspaceSnapshot,
    mine: &WorkspaceSnapshot,
    other: &WorkspaceSnapshot,
) -> Option<Merge> {
    let b = serde_json::to_value(base).ok()?;
    let m = serde_json::to_value(mine).ok()?;
    let mut out = serde_json::to_value(other).ok()?;
    // Independent project domains can change at once. Two incompatible
    // edits in the same domain must be resolved explicitly, never last-write-wins.
    let project_keys: BTreeSet<_> = base.projects.keys().chain(mine.projects.keys())
        .chain(other.projects.keys()).collect();
    for key in project_keys {
        let selected = choose(base.projects.get(key), mine.projects.get(key), other.projects.get(key))?;
        let projects = out["projects"].as_object_mut()?;
        if let Some(value) = selected {
            projects.insert(key.clone(), value.clone());
        } else {
            projects.remove(key);
        }
    }
    for (k, v) in m.as_object()? {
        if KINDS.contains(&k.as_str()) || matches!(k.as_str(), "visits" | "user" | "projects") {
            continue;
        }
        out[k] = choose(b.get(k), Some(v), out.get(k))??.clone();
    }
    let ids: BTreeSet<_> = base
        .docs
        .iter()
        .chain(mine.docs.iter())
        .chain(other.docs.iter())
        .map(|d| d.id)
        .collect();
    let mut next = ids.last().copied().unwrap_or(0);
    let mut copies = BTreeMap::new();
    // Process only IDs changed locally. Preserve the server's ordering and remote-only rows.
    let changed = Delta::between(0, base, mine);
    let mut dirty = BTreeSet::new();
    for (k, rows) in changed.rows {
        for r in rows {
            dirty.insert(r[key(&k)].as_u64()?);
        }
        if changed.order.contains_key(&k) {
            let old = index(&b[&k], &k)?;
            let new = index(&m[&k], &k)?;
            dirty.extend(old.keys().filter(|id| !new.contains_key(id)));
        }
    }
    for id in dirty {
        let old = Value::Object(record(&b, id)?);
        let local = Value::Object(record(&m, id)?);
        let remote = Value::Object(record(&out, id)?);
        // Two disconnected clients can allocate the same ID. A conflict copy
        // alone cannot redirect arbitrary project metadata (bindings, daily
        // notes, automation receipts) safely. Require an explicit import instead.
        if !old["docs"].is_object() && local["docs"].is_object()
            && remote["docs"].is_object() && local != remote
            && (!mine.projects.is_empty() || !other.projects.is_empty()
                || mine.docs.iter().any(|d| d.parent_id == Some(id))) {
            return None;
        }
        let (target, chosen) = if let Some(chosen) = combine(&old, &local, &remote) {
            (id, chosen)
        } else {
            if !local["docs"].is_object() || local["docs"]["kind"] == "folder" {
                return None;
            }
            next = next.checked_add(1).filter(|n| *n < 9_007_199_254_740_992)?;
            let mut copy = local;
            copy["docs"]["title"] =
                json!(format!("{} · 冲突副本", copy["docs"]["title"].as_str()?));
            copy["docs"]["trashed"] = json!(false);
            copy["docs"]["deletedAt"] = Value::Null;
            copies.insert(id, next);
            (next, copy)
        };
        for k in KINDS {
            let dst = out[k].as_array_mut()?;
            let pos = dst.iter().position(|r| r[key(k)].as_u64() == Some(target));
            if let Some(row) = chosen.get(k) {
                let mut row = row.clone();
                row[key(k)] = json!(target);
                if let Some(i) = pos {
                    dst[i] = row;
                } else {
                    dst.push(row)
                }
            } else if let Some(i) = pos {
                dst.remove(i);
            }
        }
    }
    let mut snapshot: WorkspaceSnapshot = serde_json::from_value(out).ok()?;
    for (&id, &when) in &mine.visits {
        let v = snapshot
            .visits
            .entry(*copies.get(&id).unwrap_or(&id))
            .or_default();
        *v = (*v).max(when);
    }
    Some(Merge { snapshot, copies })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::seed::default_snapshot;
    #[test]
    fn delta_omits_unchanged_content_and_roundtrips() {
        let mut base = default_snapshot();
        base.doc_contents[0].markdown = "private".repeat(60000);
        let mut mine = base.clone();
        mine.docs[0].starred = !mine.docs[0].starred;
        mine.visits.insert(1, 123);
        let d = Delta::between(9, &base, &mine);
        assert!(serde_json::to_vec(&d).unwrap().len() < 2048);
        assert_eq!(d.apply(base), Some(mine));
    }
    #[test]
    fn concurrent_edits_survive_under_distinct_ids() {
        let base = default_snapshot();
        let mut a = base.clone();
        let mut b = base.clone();
        a.doc_contents[0].markdown = "one".into();
        b.doc_contents[0].markdown = "two".into();
        let result = reconcile(&base, &a, &b).unwrap();
        assert_eq!(result.copies.len(), 1);
        for msg in ["one", "two"] {
            assert!(result
                .snapshot
                .doc_contents
                .iter()
                .any(|d| d.markdown == msg));
        }
        assert_eq!(
            Delta::between(2, &b, &result.snapshot).apply(b),
            Some(result.snapshot)
        );
    }
    #[test]
    fn independent_edits_merge_and_retries_do_not_duplicate() {
        let base = default_snapshot();
        let mut a = base.clone();
        let mut b = base.clone();
        a.doc_contents[0].markdown = "local".into();
        b.docs[0].starred = !b.docs[0].starred;
        let merge = reconcile(&base, &a, &b).unwrap();
        assert!(merge.copies.is_empty());
        assert_eq!(merge.snapshot.doc_contents[0].markdown, "local");
        assert_eq!(merge.snapshot.docs[0].starred, b.docs[0].starred);
        assert!(reconcile(&base, &a, &a).unwrap().copies.is_empty());
    }
}
