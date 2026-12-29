use super::*;
use crate::WorkspaceSnapshot;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum RestoreMode {
    #[default]
    Copy,
    Replace,
    Migrate,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Plan {
    pub destination: u64,
    pub docs: usize,
    pub files: Vec<usize>,
    pub bytes: u64,
    pub dropped: usize,
    pub unsupported: usize,
}

const SOURCE_KEY: &str = "continuity";
/// Tie legacy TAR file positions to stable source URLs without changing the
/// TAR v1 manifest. Never accept URLs as filesystem paths or network targets.
pub fn source_index(s: &mut WorkspaceSnapshot, urls: Vec<String>) {
    let mut value = serde_json::json!({"fileUrls":urls});
    if let Some(pin) = s.projects.get(SOURCE_KEY) {
        for key in ["pinMaxId", "pinRoot", "pinParent"] {
            if let Some(id) = pin[key].as_u64() {
                value[key] = id.into();
            }
        }
    }
    s.projects.insert(SOURCE_KEY.into(), value);
}
fn valid_url(raw: &str) -> bool {
    if let Some(id) = raw.strip_prefix("/api/files/") {
        return !id.is_empty() && id.bytes().all(|b| b.is_ascii_digit());
    }
    raw.strip_prefix("/api/cloud/files/")
        .is_some_and(|id| id.len() == 36 && id.bytes().all(|b| b.is_ascii_hexdigit() || b == b'-'))
}
pub fn sources(s: &WorkspaceSnapshot) -> Vec<String> {
    s.projects
        .get(SOURCE_KEY)
        .and_then(|v| v.get("fileUrls"))
        .and_then(|v| serde_json::from_value(v.clone()).ok())
        .unwrap_or_default()
}
fn file_selection(
    s: &WorkspaceSnapshot,
    ids: &BTreeSet<u64>,
    all: bool,
    count: usize,
) -> Result<Vec<usize>, String> {
    let urls = sources(s);
    if !urls.is_empty()
        && (urls.len() != count
            || urls.iter().any(|url| !valid_url(url))
            || urls.iter().collect::<BTreeSet<_>>().len() != urls.len())
    {
        return Err("Invalid attachment index".into());
    }
    if all {
        return Ok((0..count).collect());
    }
    let re = regex::Regex::new(r"/api/(?:cloud/files/[a-fA-F0-9-]{36}|files/[0-9]+)")
        .expect("valid file link pattern");
    let mut selected = s
        .attachments
        .iter()
        .filter(|a| ids.contains(&a.doc_id))
        .map(|a| a.url.as_str())
        .collect::<BTreeSet<_>>();
    for d in &s.doc_contents {
        if ids.contains(&d.doc_id) {
            selected.extend(re.find_iter(&d.markdown).map(|m| m.as_str()));
        }
    }
    Ok(urls
        .iter()
        .enumerate()
        .filter_map(|(i, url)| selected.contains(url.as_str()).then_some(i))
        .collect())
}

fn empty(s: &WorkspaceSnapshot) -> bool {
    s.docs.is_empty()
        && s.doc_contents.is_empty()
        && s.sheets.is_empty()
        && s.bases.is_empty()
        && s.slides.is_empty()
        && s.boards.is_empty()
        && s.attachments.is_empty()
        && s.messages.is_empty()
        && s.ai_turns.is_empty()
        && s.channels.is_empty()
        && s.projects.is_empty()
        && s.wiki_spaces.is_empty()
        && s.org_members.is_empty()
        && s.collaborators.is_empty()
        && s.noema == Default::default()
}

pub fn preview(
    target: &WorkspaceSnapshot,
    inspection: &Inspection,
    root: Option<u64>,
    mode: RestoreMode,
) -> Result<Plan, String> {
    let [space] = target.workspaces.as_slice() else {
        return Err("Select an explicit destination workspace".into());
    };
    preview_in(target, inspection, root, mode, space.id)
}

pub fn preview_in(
    target: &WorkspaceSnapshot,
    inspection: &Inspection,
    root: Option<u64>,
    mode: RestoreMode,
    destination: u64,
) -> Result<Plan, String> {
    if !target
        .workspaces
        .iter()
        .any(|w| w.id == destination && w.owner_id == target.user.id)
    {
        return Err("Select a workspace owned by the current account".into());
    }
    if mode == RestoreMode::Migrate && target.workspaces.len() != 1 {
        return Err("A complete migration requires a single empty workspace".into());
    }
    validate(&inspection.snapshot)?;
    file_bytes(&inspection.files)?;
    if mode == RestoreMode::Migrate && (!empty(target) || root.is_some()) {
        return Err("A complete migration requires a new, empty target workspace".into());
    }
    let source = &inspection.snapshot;
    let ids = selection(source, root)?;
    if mode == RestoreMode::Replace {
        let id = root.ok_or("Select one document before replacing")?;
        if crate::references::has_dependents(target, id) {
            return Err(
                "This source has live references. Restore a copy to avoid publishing old data."
                    .into(),
            );
        }
        if ids.len() != 1
            || !target.docs.iter().any(|d| {
                d.id == id
                    && d.workspace_id == destination
                    && !d.trashed
                    && d.kind != "folder"
                    && source
                        .docs
                        .iter()
                        .any(|s| s.id == id && s.kind == d.kind && s.title == d.title)
            })
        {
            return Err(
                "Replace requires the same document and type. Restore a copy instead.".into(),
            );
        }
    }
    let files = file_selection(source, &ids, root.is_none(), inspection.files.len())?;
    let bytes = files
        .iter()
        .map(|&idx| inspection.files[idx].size)
        .sum::<u64>();
    // Use full-length destination URLs here so quota includes rewritten
    // attachment links even before the server allocates their UUIDs.
    let source_urls = sources(source);
    let projected = files
        .iter()
        .filter_map(|&i| {
            source_urls.get(i).map(|url| {
                (
                    url.clone(),
                    "/api/cloud/files/00000000-0000-0000-0000-000000000000".to_owned(),
                )
            })
        })
        .collect();
    let data = build(target, source, &ids, mode, &projected, destination)?;
    let json = serde_json::to_vec(&data)
        .map_err(|_| "Invalid backup")?
        .len() as u64;
    let current = serde_json::to_vec(target)
        .map_err(|_| "Invalid target")?
        .len() as u64;
    if json > MAX_WORKSPACE {
        return Err("Result exceeds the 64 MiB snapshot limit".into());
    }
    let total = bytes + json;
    if inspection
        .used
        .saturating_sub(if inspection.revision > 0 { current } else { 0 })
        .saturating_add(total)
        > inspection.limit.min(MAX_TOTAL)
    {
        return Err("Not enough storage for this restore".into());
    }
    let dropped = source.collaborators.len() + source.org_members.len();
    let unsupported = source
        .projects
        .keys()
        .filter(|k| {
            !(matches!(k.as_str(), "references" | "formats" | SOURCE_KEY)
                || (mode == RestoreMode::Migrate
                    && (matches!(k.as_str(), "knowledge" | "automation") || crate::hub::teams::portable_area(k))))
        })
        .count();
    Ok(Plan {
        destination,
        docs: ids.len(),
        files,
        bytes: total,
        dropped,
        unsupported,
    })
}

/// Commit to memory only after host has independently verified every uploaded blob.
pub fn apply(
    target: &WorkspaceSnapshot,
    inspection: &Inspection,
    root: Option<u64>,
    mode: RestoreMode,
    uploaded: &BTreeMap<usize, String>,
) -> Result<WorkspaceSnapshot, String> {
    let [space] = target.workspaces.as_slice() else {
        return Err("Select an explicit destination workspace".into());
    };
    apply_in(target, inspection, root, mode, uploaded, space.id)
}

pub fn apply_in(
    target: &WorkspaceSnapshot,
    inspection: &Inspection,
    root: Option<u64>,
    mode: RestoreMode,
    uploaded: &BTreeMap<usize, String>,
    destination: u64,
) -> Result<WorkspaceSnapshot, String> {
    let plan = preview_in(target, inspection, root, mode, destination)?;
    let urls = sources(&inspection.snapshot);
    let mut mapping = BTreeMap::new();
    if uploaded.len() != plan.files.len()
        || uploaded.values().collect::<BTreeSet<_>>().len() != uploaded.len()
    {
        return Err("Transfer incomplete".into());
    }
    for i in plan.files {
        let id = uploaded.get(&i).ok_or("Missing upload receipt")?;
        let target = format!("/api/cloud/files/{id}");
        if !valid_url(&target) {
            return Err("Invalid upload receipt".into());
        }
        if let Some(old) = urls.get(i) {
            mapping.insert(old.clone(), target);
        }
    }
    let ids = selection(&inspection.snapshot, root)?;
    let result = build(
        target,
        &inspection.snapshot,
        &ids,
        mode,
        &mapping,
        destination,
    )?;
    validate(&result)?;
    Ok(result)
}

fn build(
    target: &WorkspaceSnapshot,
    source: &WorkspaceSnapshot,
    ids: &BTreeSet<u64>,
    mode: RestoreMode,
    urls: &BTreeMap<String, String>,
    destination: u64,
) -> Result<WorkspaceSnapshot, String> {
    let mut out = target.clone();
    if mode == RestoreMode::Migrate {
        out = source.clone();
        reset_grants(&mut out)?;
        out.user = target.user.clone();
        for w in &mut out.workspaces {
            w.owner_id = out.user.id
        }
        out.collaborators.clear();
        out.org_members.clear();
        out.channels.clear();
        out.messages.clear();
        out.notifications.clear();
        out.visits.clear();
        out.projects.retain(|k, _| {
            matches!(
                k.as_str(),
                "references" | "formats" | "knowledge" | "automation"
            ) || crate::hub::teams::portable_area(k)
        });
        out.attachments.retain(|a| urls.contains_key(&a.url));
        rewrite_urls(&mut out, urls, ids);
        return Ok(out);
    }
    let next = crate::project::next_id(target);
    if target.docs.iter().any(|d| d.id >= next) {
        return Err("No new safe document identifiers".into());
    }
    if next.saturating_add(ids.len() as u64) >= MAX_ID {
        return Err("No free document identifier".into());
    }
    let map = ids
        .iter()
        .enumerate()
        .map(|(i, &id)| (id, next + i as u64))
        .collect::<BTreeMap<_, _>>();
    // Even explicit replacement creates a fresh ID. Previously shared IDs,
    // comments and their raw contents are immutable during restore.
    insert_copies(&mut out, source, &map, urls, destination)?;
    if mode == RestoreMode::Replace {
        let id = *ids.first().ok_or("Missing source")?;
        let old = target
            .docs
            .iter()
            .find(|d| d.id == id && d.workspace_id == destination)
            .ok_or("Missing destination")?;
        let fresh = out
            .docs
            .iter_mut()
            .find(|d| d.id == map[&id])
            .ok_or("Missing restored document")?;
        fresh.parent_id = old.parent_id;
        fresh.location.clone_from(&old.location);
        fresh.title = format!("{} · 恢复版", old.title);
    }
    if let Some(refs) = crate::references::subset(source, &map) {
        crate::references::merge(&mut out, refs)?;
    }
    Ok(out)
}

fn insert_copies(
    out: &mut WorkspaceSnapshot,
    src: &WorkspaceSnapshot,
    map: &BTreeMap<u64, u64>,
    urls: &BTreeMap<String, String>,
    destination: u64,
) -> Result<(), String> {
    let space = out
        .workspaces
        .iter()
        .find(|w| w.id == destination && w.owner_id == out.user.id)
        .ok_or("Missing target workspace")?;
    for doc in &src.docs {
        let Some(&new) = map.get(&doc.id) else {
            continue;
        };
        let mut copy = doc.clone();
        copy.id = new;
        copy.parent_id = doc.parent_id.and_then(|parent| map.get(&parent).copied());
        copy.workspace_id = space.id;
        copy.location = space.name.clone();
        copy.creator_name = out.user.name.clone();
        if copy.parent_id.is_none() {
            copy.title.push_str(" · 已恢复")
        }
        copy.pinned = false;
        copy.starred = false;
        out.docs.push(copy);
    }
    macro_rules! copy_rows {
        ($field:ident) => {
            for item in &src.$field {
                if let Some(&new) = map.get(&item.doc_id) {
                    let mut row = item.clone();
                    row.doc_id = new;
                    row.revision = 1;
                    out.$field.push(row)
                }
            }
        };
    }
    copy_rows!(doc_contents);
    copy_rows!(sheets);
    copy_rows!(boards);
    copy_rows!(bases);
    copy_rows!(slides);
    // Attachment metadata is independently searchable. A file need not have
    // an inline Markdown reference, but must have a checked, new target URL.
    let mut next_attachment = out
        .attachments
        .iter()
        .map(|a| a.id)
        .chain(out.docs.iter().map(|d| d.id))
        .max()
        .unwrap_or(0);
    for item in &src.attachments {
        let Some(&doc_id) = map.get(&item.doc_id) else {
            continue;
        };
        if !urls.contains_key(&item.url) {
            return Err(
                "Selected attachment has no verified file mapping. Re-export from its source."
                    .into(),
            );
        }
        next_attachment = next_attachment
            .checked_add(1)
            .filter(|n| *n < MAX_ID)
            .ok_or("No safe attachment IDs")?;
        let mut copy = item.clone();
        copy.id = next_attachment;
        copy.doc_id = doc_id;
        out.attachments.push(copy);
    }
    let ids = map.values().copied().collect::<BTreeSet<_>>();
    let doc_links = regex::Regex::new(r"/doc/([0-9]+)").expect("document URI pattern");
    for row in &mut out.doc_contents {
        if !ids.contains(&row.doc_id) {
            continue;
        }
        row.markdown = doc_links
            .replace_all(&row.markdown, |c: &regex::Captures<'_>| {
                c[1].parse::<u64>()
                    .ok()
                    .and_then(|id| map.get(&id))
                    .map(|id| format!("/doc/{id}"))
                    .unwrap_or_else(|| c[0].to_owned())
            })
            .into_owned();
    }
    if let Some(catalog) = crate::formats::subset(src, map) {
        crate::formats::merge(out, catalog)?;
    }
    rewrite_urls(out, urls, &ids);
    Ok(())
}
pub fn rewrite_urls(
    s: &mut WorkspaceSnapshot,
    urls: &BTreeMap<String, String>,
    ids: &BTreeSet<u64>,
) {
    let re = regex::Regex::new(r"/api/(?:cloud/files/[a-fA-F0-9-]{36}|files/[0-9]+)")
        .expect("attachment link pattern");
    for doc in &mut s.doc_contents {
        if ids.contains(&doc.doc_id) {
            doc.markdown = re
                .replace_all(&doc.markdown, |c: &regex::Captures<'_>| {
                    urls.get(&c[0]).cloned().unwrap_or_else(|| c[0].to_owned())
                })
                .into_owned();
        }
    }
    for a in &mut s.attachments {
        if let Some(url) = urls.get(&a.url).filter(|_| ids.contains(&a.doc_id)) {
            a.url.clone_from(url)
        }
    }
}

/// Cross-account restores are never a way to carry sharing capabilities,
/// approved reference grants, model settings or undo history to another user.
pub fn reset_grants(s: &mut WorkspaceSnapshot) -> Result<(), String> {
    crate::hub::teams::sanitize_hub(s);
    let ids = s
        .docs
        .iter()
        .filter(|d| !d.trashed)
        .map(|d| (d.id, d.id))
        .collect();
    let refs = crate::references::subset(s, &ids);
    s.projects.remove("references");
    s.projects.remove("delivery");
    if let Some(data) = refs {
        crate::references::merge(s, data)?
    }
    Ok(())
}
