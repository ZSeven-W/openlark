//! Owner-scoped, revision-checked cross-file references. Consumers including
//! exports and guest links see ordinary materialized values, never selectors.
mod blueprint;
mod projection;
mod source;
mod structural;
#[cfg(test)]
mod tests;

use crate::{BaseStatus, WorkspaceSnapshot};
pub use blueprint::{instantiate, merge, template};
use serde::{Deserialize, Serialize};
use source::authorize;
pub use source::{can_link, table, Field, Range};
use std::collections::{BTreeMap, BTreeSet};
pub use structural::insert_row;
const KEY: &str = "references";
const MAX_BINDINGS: usize = 1_024;
const MAX_STORE_BYTES: usize = 6 * 1024 * 1024;
const MAX_UNDO_BYTES: usize = 1_048_576;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum Source {
    Cells {
        doc: u64,
        tab: u64,
        range: Range,
    },
    Record {
        doc: u64,
        record: u64,
        field: Field,
    },
    Filter {
        doc: u64,
        status: Option<BaseStatus>,
        field: Field,
    },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum Target {
    Doc { doc: u64 },
    Slide { doc: u64, page: u64, element: u64 },
    Board { doc: u64, node: String },
}
impl Target {
    pub fn id(&self) -> u64 {
        match self {
            Self::Doc { doc } | Self::Slide { doc, .. } | Self::Board { doc, .. } => *doc,
        }
    }
    fn remap(&mut self, id: u64) {
        match self {
            Self::Doc { doc } | Self::Slide { doc, .. } | Self::Board { doc, .. } => *doc = id,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub enum Display {
    #[default]
    Value,
    Table,
    Chart,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub enum Mode {
    #[default]
    Review,
    Follow,
    Frozen,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Reading {
    pub rows: Vec<Vec<String>>,
    pub revision: u64,
    pub locator: String,
}
impl Reading {
    pub fn summary(&self) -> String {
        let mut cells = self.rows.iter().flatten();
        let mut text = cells
            .by_ref()
            .take(4)
            .map(|s| s.chars().take(26).collect::<String>())
            .collect::<Vec<_>>()
            .join(" · ");
        if cells.next().is_some() {
            text.push_str(" …")
        }
        if text.trim().is_empty() {
            text.push('—');
        }
        text
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Operation {
    Linked,
    Accepted,
    Undone,
    Followed,
    Restored,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Revision {
    pub actor: String,
    pub operation: Operation,
    pub time: u64,
    pub value: Reading,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Binding {
    pub id: u64,
    pub caption: String,
    pub source: Source,
    pub target: Target,
    pub mode: Mode,
    pub display: Display,
    pub accepted: Reading,
    pub history: Vec<Revision>,
    workspace: u64,
    principal: u64,
    revoked: bool,
}
impl Binding {
    fn scope(&self, ws: &WorkspaceSnapshot) -> Result<(), Error> {
        let target = authorize(ws, self.target.id())?;
        if target.workspace_id != self.workspace || ws.user.id != self.principal {
            return Err(Error::Access);
        }
        if self.revoked {
            return Err(Error::Revoked);
        }
        let source = authorize(ws, self.source.id())?;
        if source.workspace_id != target.workspace_id {
            return Err(Error::Access);
        }
        Ok(())
    }
    pub fn current(&self, ws: &WorkspaceSnapshot) -> Result<Reading, Error> {
        self.scope(ws)?;
        table(ws, &self.source)
    }
    pub fn revoked(&self) -> bool {
        self.revoked
    }
    fn log(&mut self, ws: &WorkspaceSnapshot, time: u64, operation: Operation) {
        self.history.push(Revision {
            actor: ws.user.name.clone(),
            time,
            operation,
            value: self.accepted.clone(),
        });
        // Cap stored revision history. Undo keeps its own short-lived prior value.
        if self.history.len() > 8 {
            self.history.remove(0);
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum Error {
    #[error("Source unavailable")]
    Unavailable,
    #[error("Source and destination must both belong to this workspace owner")]
    Access,
    #[error("Source access revoked")]
    Revoked,
    #[error("Invalid or oversized selection")]
    Range,
    #[error("Linked content was manually changed or removed")]
    Edited,
    #[error("Duplicate paragraph. Choose a distinct reference label")]
    Ambiguous,
    #[error("The source or selection changed. Refresh before applying")]
    Stale,
    #[error("Choose up to five non-negative integer values, optionally with a label column")]
    Chart,
    #[error("The slide table can show up to four rows by four columns")]
    SlideTable,
    #[error("The reference index cannot be read")]
    InvalidIndex,
    #[error("No matching reference")]
    Missing,
    #[error("Too much reference data. Use smaller selections")]
    Limit,
    #[error("The insertion would affect unsupported formulas")]
    Formula,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Registry {
    next: u64,
    links: Vec<Binding>,
    undo: Vec<Step>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct Step {
    id: u64,
    before: Reading,
    after: Reading,
}

impl Registry {
    fn load(ws: &WorkspaceSnapshot) -> Result<Self, Error> {
        let Some(raw) = ws.projects.get(KEY) else {
            return Ok(Self::default());
        };
        let data: Self = serde_json::from_value(raw.clone()).map_err(|_| Error::InvalidIndex)?;
        let mut ids = BTreeSet::new();
        if data.links.len() > MAX_BINDINGS
            || data.links.iter().any(|b| {
                b.id > data.next
                    || b.id == 0
                    || !ids.insert(b.id)
                    || b.history.len() > 8
                    || b.caption.trim().is_empty()
                    || b.caption.chars().count() > 72
            })
        {
            return Err(Error::InvalidIndex);
        }
        Ok(data)
    }
    fn encoded(&self) -> Result<serde_json::Value, Error> {
        let out = serde_json::to_value(self).map_err(|_| Error::InvalidIndex)?;
        if serde_json::to_vec(&out)
            .map_err(|_| Error::InvalidIndex)?
            .len()
            > MAX_STORE_BYTES
        {
            return Err(Error::Limit);
        }
        Ok(out)
    }
    fn commit(&self, ws: &mut WorkspaceSnapshot) -> Result<(), Error> {
        let data = self.encoded()?;
        ws.projects.insert(KEY.into(), data);
        Ok(())
    }
    fn get_mut(&mut self, id: u64) -> Result<&mut Binding, Error> {
        self.links
            .iter_mut()
            .find(|b| b.id == id)
            .ok_or(Error::Missing)
    }
}

pub fn bindings(ws: &WorkspaceSnapshot) -> Result<Vec<Binding>, Error> {
    let mut idx = Registry::load(ws)?;
    idx.links.retain(|b| authorize(ws, b.target.id()).is_ok());
    for b in &mut idx.links {
        if b.scope(ws).is_err() {
            b.history.clear();
        }
    }
    Ok(idx.links)
}

pub fn has_dependents(ws: &WorkspaceSnapshot, id: u64) -> bool {
    Registry::load(ws).is_ok_and(|idx| idx.links.iter().any(|b| b.source.id() == id))
}

pub fn subset(ws: &WorkspaceSnapshot, map: &BTreeMap<u64, u64>) -> Option<serde_json::Value> {
    let mut idx = Registry::load(ws).ok()?;
    idx.undo.clear();
    idx.links.retain_mut(|b| {
        let Some((&src, &dst)) = map.get(&b.source.id()).zip(map.get(&b.target.id())) else {
            return false;
        };
        if b.scope(ws).is_err() {
            return false;
        }
        b.history.clear();
        if src != b.source.id() || dst != b.target.id() {
            b.mode = Mode::Frozen;
            b.revoked = true;
        }
        b.source.remap(src);
        b.target.remap(dst);
        true
    });
    if idx.links.is_empty() {
        None
    } else {
        idx.encoded().ok()
    }
}

/// Creating a binding requires explicit approval of the exact source material
/// previewed by the user. bind() also verifies the destination workspace.
#[derive(Clone, Debug)]
pub struct LinkRequest {
    pub source: Source,
    pub target: Target,
    pub display: Display,
    pub caption: String,
    pub mode: Mode,
    pub expected: Reading,
}

pub fn bind(ws: &mut WorkspaceSnapshot, request: LinkRequest, time: u64) -> Result<u64, Error> {
    let mut idx = Registry::load(ws)?;
    if idx.links.len() >= MAX_BINDINGS {
        return Err(Error::Limit);
    }
    let id = idx.next.checked_add(1).ok_or(Error::Limit)?;
    let mut b = Binding {
        id,
        workspace: authorize(ws, request.source.id())?.workspace_id,
        principal: ws.user.id,
        caption: request
            .caption
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" "),
        source: request.source,
        target: request.target,
        display: request.display,
        mode: request.mode,
        accepted: request.expected,
        history: vec![],
        revoked: false,
    };
    if b.caption.is_empty()
        || b.caption.chars().count() > 72
        || b.caption
            .starts_with(['#', '|', '>', '-', ':', '*', '+', '`'])
    {
        return Err(Error::Range);
    }
    if b.current(ws)? != b.accepted {
        return Err(Error::Stale);
    }
    let mut next = ws.clone();
    b.append(&mut next)?;
    b.log(ws, time, Operation::Linked);
    idx.links.push(b);
    idx.next = id;
    idx.commit(&mut next)?;
    *ws = next;
    Ok(id)
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Change {
    pub id: u64,
    pub target: u64,
    pub old: Reading,
    pub new: Reading,
    pub mode: Mode,
}

/// Frozen links do not poll the source; inaccessible links are never populated
/// using stale historical readings.
pub fn preview(ws: &WorkspaceSnapshot) -> Result<Vec<Change>, Error> {
    let mut out = vec![];
    for b in bindings(ws)? {
        if b.mode == Mode::Frozen {
            continue;
        }
        if let Ok(new) = b.current(ws) {
            if new.rows != b.accepted.rows {
                out.push(Change {
                    id: b.id,
                    target: b.target.id(),
                    mode: b.mode,
                    old: b.accepted,
                    new,
                });
            }
        }
    }
    Ok(out)
}

pub fn inbox(ws: &WorkspaceSnapshot) -> Vec<(u64, String, String)> {
    let mut out = Vec::new();
    for b in bindings(ws).unwrap_or_default() {
        if b.mode == Mode::Frozen && !b.revoked {
            continue;
        }
        let kind = match b.current(ws) {
            Ok(r) if r.rows == b.accepted.rows => continue,
            Ok(_) => "待更新",
            Err(Error::Access | Error::Revoked) => "权限变更",
            Err(_) => "来源不可用",
        };
        out.push((
            b.target.id(),
            format!("ref-{}", b.id),
            format!("{} · {kind}", b.caption),
        ));
    }
    out
}

pub fn set_mode(ws: &mut WorkspaceSnapshot, id: u64, mode: Mode) -> Result<(), Error> {
    let mut idx = Registry::load(ws)?;
    let b = idx.get_mut(id)?;
    if mode != Mode::Frozen {
        b.scope(ws)?;
    } else {
        authorize(ws, b.target.id())?;
    }
    b.mode = mode;
    idx.commit(ws)
}

/// Revocation keeps previously published values intact, discards private
/// revision snapshots and prevents future reads. Re-enabling requires both
/// workspace memberships to be independently valid again.
pub fn grant(ws: &mut WorkspaceSnapshot, id: u64, enabled: bool) -> Result<(), Error> {
    let mut idx = Registry::load(ws)?;
    let b = idx.get_mut(id)?;
    authorize(ws, b.target.id())?;
    b.revoked = !enabled;
    b.mode = if enabled { Mode::Review } else { Mode::Frozen };
    if enabled {
        let d = authorize(ws, b.source.id())?;
        b.workspace = d.workspace_id;
        b.principal = ws.user.id;
        b.scope(ws)?;
    } else {
        b.history.clear();
        idx.undo.retain(|s| s.id != id);
    }
    idx.commit(ws)
}

pub fn unlink(ws: &mut WorkspaceSnapshot, id: u64) -> Result<(), Error> {
    let mut idx = Registry::load(ws)?;
    let b = idx.get_mut(id)?;
    authorize(ws, b.target.id())?;
    idx.links.retain(|b| b.id != id);
    idx.undo.retain(|s| s.id != id);
    idx.commit(ws)
}

pub fn can_undo(ws: &WorkspaceSnapshot) -> bool {
    Registry::load(ws).is_ok_and(|r| !r.undo.is_empty())
}

/// A batch either applies against the revisions that were reviewed or leaves
/// the entire workspace untouched, including document revisions and undo state.
pub fn apply(ws: &mut WorkspaceSnapshot, changes: &[Change], time: u64) -> Result<usize, Error> {
    if changes.is_empty() {
        return Ok(0);
    }
    let mut next = ws.clone();
    let mut idx = Registry::load(ws)?;
    let mut undo = Vec::new();
    let mut seen = BTreeSet::new();
    for c in changes {
        let b = idx.get_mut(c.id)?;
        if !seen.insert(c.id)
            || b.target.id() != c.target
            || b.mode != c.mode
            || b.mode == Mode::Frozen
            || b.accepted != c.old
            || b.current(ws)? != c.new
        {
            return Err(Error::Stale);
        }
        b.replace(&mut next, &c.new)?;
        undo.push(Step {
            id: b.id,
            before: b.accepted.clone(),
            after: c.new.clone(),
        });
        b.accepted = c.new.clone();
        b.log(
            ws,
            time,
            if b.mode == Mode::Follow {
                Operation::Followed
            } else {
                Operation::Accepted
            },
        );
    }
    if serde_json::to_vec(&undo)
        .map_err(|_| Error::InvalidIndex)?
        .len()
        > MAX_UNDO_BYTES
    {
        return Err(Error::Limit);
    }
    idx.undo = undo;
    idx.commit(&mut next)?;
    *ws = next;
    Ok(changes.len())
}

pub fn follow(ws: &mut WorkspaceSnapshot, time: u64) -> Result<usize, Error> {
    let Some(index) = ws.projects.get(KEY) else {
        return Ok(0);
    };
    // Do not scan workbooks on host ticks unless this project opted in.
    if index
        .get("links")
        .and_then(|l| l.as_array())
        .is_none_or(|list| {
            !list
                .iter()
                .any(|b| b.get("mode").and_then(|m| m.as_str()) == Some("follow"))
        })
    {
        return Ok(0);
    }
    let mut pending = vec![];
    for b in bindings(ws)?.into_iter().filter(|b| b.mode == Mode::Follow) {
        if let Ok(new) = b.current(ws) {
            if new.rows != b.accepted.rows {
                pending.push(Change {
                    id: b.id,
                    target: b.target.id(),
                    mode: b.mode,
                    old: b.accepted,
                    new,
                });
            }
        }
    }
    apply(ws, &pending, time)
}

pub fn freeze_at(
    ws: &mut WorkspaceSnapshot,
    id: u64,
    selected: &Revision,
    time: u64,
) -> Result<(), Error> {
    let mut idx = Registry::load(ws)?;
    let b = idx.get_mut(id)?;
    b.scope(ws)?;
    if !b.history.contains(selected) {
        return Err(Error::Stale);
    }
    let mut next = ws.clone();
    b.replace(&mut next, &selected.value)?;
    let step = Step {
        id,
        before: b.accepted.clone(),
        after: selected.value.clone(),
    };
    b.accepted = selected.value.clone();
    b.mode = Mode::Frozen;
    b.log(ws, time, Operation::Restored);
    idx.undo = vec![step];
    idx.commit(&mut next)?;
    *ws = next;
    Ok(())
}

#[derive(Default, Debug, PartialEq, Eq)]
pub struct Undo {
    pub reverted: usize,
    pub kept: usize,
}

pub fn undo(ws: &mut WorkspaceSnapshot, time: u64) -> Result<Undo, Error> {
    let mut idx = Registry::load(ws)?;
    let mut next = ws.clone();
    let mut report = Undo::default();
    if idx.undo.is_empty() {
        return Err(Error::Missing);
    }
    for step in std::mem::take(&mut idx.undo).into_iter().rev() {
        let b = idx.get_mut(step.id)?;
        if b.accepted != step.after
            || b.scope(ws).is_err()
            || b.replace(&mut next, &step.before).is_err()
        {
            report.kept += 1;
            continue;
        }
        b.accepted = step.before;
        if b.mode == Mode::Follow {
            b.mode = Mode::Review
        }
        b.log(ws, time, Operation::Undone);
        report.reverted += 1;
    }
    idx.commit(&mut next)?;
    *ws = next;
    Ok(report)
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Impact {
    pub id: u64,
    pub source: u64,
    pub target: u64,
    pub title: String,
    pub location: String,
    pub owner: String,
    pub mode: Mode,
    pub display: Display,
}

pub fn impacts(
    ws: &WorkspaceSnapshot,
    sources: &[u64],
    record: Option<u64>,
) -> Result<Vec<Impact>, Error> {
    let mut out = vec![];
    let sources = sources.iter().copied().collect::<BTreeSet<_>>();
    for b in bindings(ws)? {
        if !sources.contains(&b.source.id()) || b.scope(ws).is_err() {
            continue;
        }
        if let Some(id) = record {
            if !b.source.includes_record(id) {
                let Source::Filter { doc, status, .. } = b.source else {
                    continue;
                };
                if !ws.bases.iter().find(|v| v.doc_id == doc).is_some_and(|t| {
                    t.records
                        .iter()
                        .any(|r| r.id == id && status.is_none_or(|s| r.status == s))
                }) {
                    continue;
                }
            }
        }
        let d = authorize(ws, b.target.id())?;
        out.push(Impact {
            id: b.id,
            source: b.source.id(),
            target: d.id,
            title: d.title.clone(),
            location: b.locator(ws).unwrap_or_else(|_| b.caption.clone()),
            owner: d.creator_name.clone(),
            mode: b.mode,
            display: b.display,
        });
    }
    Ok(out)
}

/// Purged IDs can be reused by a later document. Never let an unrelated new
/// file inherit the old document's live links or revision history.
pub fn forget_document(ws: &mut WorkspaceSnapshot, doc: u64) -> Result<(), Error> {
    if !ws.projects.contains_key(KEY) {
        return Ok(());
    }
    let mut idx = Registry::load(ws)?;
    idx.links
        .retain(|b| b.source.id() != doc && b.target.id() != doc);
    idx.undo.retain(|s| idx.links.iter().any(|b| b.id == s.id));
    if idx.links.is_empty() {
        ws.projects.remove(KEY);
        return Ok(());
    }
    idx.commit(ws)
}

/// A removed record can be recreated with the same numeric key. Keep its
/// accepted value, but drop direct links. Independent saved filters stay live.
pub fn forget_record(ws: &mut WorkspaceSnapshot, doc: u64, record: u64) -> Result<(), Error> {
    if !ws.projects.contains_key(KEY) {
        return Ok(());
    }
    let mut idx = Registry::load(ws)?;
    idx.links
        .retain(|b| b.source.id() != doc || !b.source.includes_record(record));
    idx.undo.retain(|s| idx.links.iter().any(|b| b.id == s.id));
    if idx.links.is_empty() {
        ws.projects.remove(KEY);
        return Ok(());
    }
    idx.commit(ws)
}
