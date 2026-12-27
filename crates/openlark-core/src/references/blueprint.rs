use super::*;

// Store positions in the list of *selected* documents and tabs, never source
// IDs, values, row labels, old names, change history or permissions.
#[derive(Serialize, Deserialize)]
struct Blueprint {
    source: usize,
    target: usize,
    selector: Selector,
    page: Option<usize>,
    display: Display,
    mode: Mode,
}

#[derive(Serialize, Deserialize)]
enum Selector {
    Cells(usize, Range),
    Record(usize, Field),
    Filter(Option<BaseStatus>, Field),
}

pub fn template(ws: &WorkspaceSnapshot, doc_ids: &[u64]) -> serde_json::Value {
    let entries = bindings(ws)
        .unwrap_or_default()
        .into_iter()
        .filter_map(|b| {
            b.scope(ws).ok()?;
            let src = b.source.id();
            let source = doc_ids.iter().position(|&id| id == src)?;
            let target = doc_ids.iter().position(|&id| id == b.target.id())?;
            let selector = match b.source {
                Source::Cells { tab, range, .. } => Selector::Cells(
                    ws.sheets
                        .iter()
                        .find(|s| s.doc_id == src)?
                        .sheets
                        .iter()
                        .position(|s| s.id == tab)?,
                    range,
                ),
                Source::Record { record, field, .. } => Selector::Record(
                    ws.bases
                        .iter()
                        .find(|s| s.doc_id == src)?
                        .records
                        .iter()
                        .position(|r| r.id == record)?,
                    field,
                ),
                Source::Filter { status, field, .. } => Selector::Filter(status, field),
            };
            let page = match b.target {
                Target::Slide { doc, page, .. } => Some(
                    ws.slides
                        .iter()
                        .find(|s| s.doc_id == doc)?
                        .pages
                        .iter()
                        .position(|p| p.id == page)?,
                ),
                _ => None,
            };
            Some(Blueprint {
                source,
                target,
                selector,
                page,
                display: b.display,
                mode: b.mode,
            })
        })
        .collect::<Vec<_>>();
    serde_json::json!(entries)
}

fn create(ws: &mut WorkspaceSnapshot, entries: Vec<Blueprint>, ids: &[u64]) -> Result<(), Error> {
    if entries.len() > MAX_BINDINGS {
        return Err(Error::Limit);
    }
    for (i, b) in entries.into_iter().enumerate() {
        let doc = *ids.get(b.source).ok_or(Error::Missing)?;
        let source = match b.selector {
            Selector::Cells(index, range) => {
                let tab = ws
                    .sheets
                    .iter()
                    .find(|s| s.doc_id == doc)
                    .and_then(|s| s.sheets.get(index))
                    .ok_or(Error::Missing)?
                    .id;
                Source::Cells { doc, tab, range }
            }
            Selector::Record(index, field) => {
                let record = ws
                    .bases
                    .iter()
                    .find(|s| s.doc_id == doc)
                    .and_then(|s| s.records.get(index))
                    .ok_or(Error::Missing)?
                    .id;
                Source::Record { doc, record, field }
            }
            Selector::Filter(status, field) => Source::Filter { doc, status, field },
        };
        let doc = *ids.get(b.target).ok_or(Error::Missing)?;
        let target = match authorize(ws, doc)?.kind.as_str() {
            "doc" => Target::Doc { doc },
            "board" | "whiteboard" => Target::Board {
                doc,
                node: String::new(),
            },
            "slides" => {
                let page = ws
                    .slides
                    .iter()
                    .find(|s| s.doc_id == doc)
                    .and_then(|s| s.pages.get(b.page.unwrap_or(0)))
                    .ok_or(Error::Missing)?
                    .id;
                Target::Slide {
                    doc,
                    page,
                    element: 0,
                }
            }
            _ => return Err(Error::Unavailable),
        };
        let expected = table(ws, &source)?;
        bind(
            ws,
            LinkRequest {
                source,
                target,
                caption: format!("↗ {}", i + 1),
                display: b.display,
                mode: b.mode,
                expected,
            },
            0,
        )?;
    }
    Ok(())
}

pub fn instantiate(
    ws: &mut WorkspaceSnapshot,
    blueprint: &serde_json::Value,
    doc_ids: &[u64],
) -> Result<(), String> {
    if blueprint.is_null() {
        return Ok(());
    }
    let items: Vec<Blueprint> =
        serde_json::from_value(blueprint.clone()).map_err(|_| Error::InvalidIndex.to_string())?;
    if items.is_empty() {
        return Ok(());
    }
    let mut next = ws.clone();
    create(&mut next, items, doc_ids).map_err(|e| e.to_string())?;
    *ws = next;
    Ok(())
}

/// Merge only relinkable materialized bindings. A restore cannot bring another
/// account's live permissions, previous audit names, or undo actions with it.
pub fn merge(dest: &mut WorkspaceSnapshot, subset: serde_json::Value) -> Result<(), String> {
    fn append(dest: &mut WorkspaceSnapshot, subset: serde_json::Value) -> Result<(), Error> {
        let imported: Registry = serde_json::from_value(subset).map_err(|_| Error::InvalidIndex)?;
        let mut idx = Registry::load(dest)?;
        if idx.links.len() + imported.links.len() > MAX_BINDINGS {
            return Err(Error::Limit);
        }
        for mut b in imported.links {
            let target = authorize(dest, b.target.id())?;
            if authorize(dest, b.source.id())?.workspace_id != target.workspace_id {
                return Err(Error::Access);
            }
            if b.caption.trim().is_empty() || b.caption.chars().count() > 72 {
                return Err(Error::InvalidIndex);
            }
            for prior in idx.links.iter().filter(|p| p.target == b.target) {
                if !matches!(b.target, Target::Doc { .. })
                    || prior.paragraph(&prior.accepted)? == b.paragraph(&b.accepted)?
                {
                    return Err(Error::Ambiguous);
                }
            }
            idx.next = idx.next.checked_add(1).ok_or(Error::Limit)?;
            b.id = idx.next;
            b.workspace = target.workspace_id;
            b.principal = dest.user.id;
            b.revoked = true;
            b.mode = Mode::Frozen;
            b.history.clear();
            idx.links.push(b)
        }
        idx.commit(dest)
    }
    append(dest, subset).map_err(|err| err.to_string())
}
