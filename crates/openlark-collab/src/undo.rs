//! Collaborative local-only `UndoManager` with live inversion, remap chains,
//! 800ms merge window, external markers, and snapshot export/import.

use std::collections::HashMap;

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::doc::Doc;
use crate::error::CollabError;
use crate::id::{id_key, Anchor, OpId, MAX_SAFE_INT, ROOT};
use crate::ops::Op;
use crate::tx::{apply_marks, index_after, prev_sibling, reconcile_marks, snapshot_block, Tx, UndoItem};

/// Serialized entry stored inside `UndoManagerSnapshot`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SerializedUndoEntry {
    pub items: Vec<UndoItem>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub marker: Option<String>,
}

/// JSON-serializable snapshot of `UndoManager` stacks and ID remappings.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UndoManagerSnapshot {
    pub v: u32,
    pub undos: Vec<SerializedUndoEntry>,
    pub redos: Vec<SerializedUndoEntry>,
    pub remap: Vec<(String, OpId)>,
}

/// Token reserving a boundary for asynchronous marker insertion.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct InsertionToken(u64);

/// Result of `UndoManager::undo`, `redo`, or `preview`.
#[derive(Debug, Clone, PartialEq)]
pub struct UndoStepResult<S> {
    pub ops: Vec<Op>,
    pub selection: Option<S>,
}

/// Options for `UndoManager::export_state`.
#[derive(Clone)]
pub struct ExportUndoOptions<'a> {
    pub max_undos: usize,
    pub max_redos: usize,
    pub allow_marker: Option<&'a dyn Fn(&str) -> bool>,
}

impl Default for ExportUndoOptions<'_> {
    fn default() -> Self {
        Self {
            max_undos: 50,
            max_redos: 20,
            allow_marker: None,
        }
    }
}

#[derive(Debug, Clone)]
struct InsertionMeta {
    previous_id: Option<u64>,
    sequence: u64,
}

#[derive(Debug, Clone)]
struct Entry<S> {
    entry_id: u64,
    items: Vec<UndoItem>,
    before: Option<S>,
    after: Option<S>,
    tag: Option<String>,
    marker: Option<String>,
    time_ms: u64,
    insertion: Option<InsertionMeta>,
}

#[derive(Debug, Clone)]
struct InsertionPoint {
    previous_id: Option<u64>,
    navigation: u64,
    sequence: u64,
}

/// Collaborative undo/redo manager over local changes only.
///
/// Entries are inverted against the *current* `Doc`, preserving remote edits made in between.
#[derive(Debug, Clone)]
pub struct UndoManager<S = Value> {
    undos: Vec<Entry<S>>,
    redos: Vec<Entry<S>>,
    remap: HashMap<OpId, OpId>,
    revision_value: u64,
    navigation_revision: u64,
    insertion_sequence: u64,
    next_entry_id: u64,
    next_token_id: u64,
    insertion_points: HashMap<u64, InsertionPoint>,
    pub merge_window_ms: u64,
    pub limit: usize,
}

impl<S> Default for UndoManager<S> {
    fn default() -> Self {
        Self::new()
    }
}

impl<S> UndoManager<S> {
    pub fn new() -> Self {
        Self {
            undos: Vec::new(),
            redos: Vec::new(),
            remap: HashMap::new(),
            revision_value: 0,
            navigation_revision: 0,
            insertion_sequence: 0,
            next_entry_id: 1,
            next_token_id: 1,
            insertion_points: HashMap::new(),
            merge_window_ms: 800,
            limit: 500,
        }
    }

    pub fn can_undo(&self) -> bool {
        !self.undos.is_empty()
    }

    pub fn can_redo(&self) -> bool {
        !self.redos.is_empty()
    }

    /// Monotonically increments whenever the local history stacks or grouping change.
    pub fn revision(&self) -> u64 {
        self.revision_value
    }

    fn alloc_entry_id(&mut self) -> u64 {
        let id = self.next_entry_id;
        self.next_entry_id += 1;
        id
    }

    /// Records a marker so an editor can keep a guarded external action in undo order.
    pub fn record_marker(&mut self, marker: &str, merged: bool, now_ms: u64) {
        self.revision_value += 1;
        self.redos.clear();
        if merged && self.undos.last().and_then(|e| e.marker.as_deref()) == Some(marker) {
            return;
        }
        let id = self.alloc_entry_id();
        self.undos.push(Entry {
            entry_id: id,
            items: Vec::new(),
            before: None,
            after: None,
            tag: None,
            marker: Some(marker.to_owned()),
            time_ms: now_ms,
            insertion: None,
        });
        if self.undos.len() > self.limit {
            self.undos.remove(0);
        }
    }

    pub fn peek_marker(&self, redo: bool) -> Option<&str> {
        let stack = if redo { &self.redos } else { &self.undos };
        stack.last().and_then(|e| e.marker.as_deref())
    }

    pub fn has_marker(&self, marker: &str) -> bool {
        self.undos
            .iter()
            .any(|e| e.marker.as_deref() == Some(marker))
            || self
                .redos
                .iter()
                .any(|e| e.marker.as_deref() == Some(marker))
    }

    /// Reserves the current boundary without mutating either history stack.
    pub fn mark_insertion_point(&mut self) -> InsertionToken {
        self.seal();
        let previous_id = self.undos.last().map(|e| e.entry_id);
        self.insertion_sequence += 1;
        let seq = self.insertion_sequence;
        let tid = self.next_token_id;
        self.next_token_id += 1;
        self.insertion_points.insert(
            tid,
            InsertionPoint {
                previous_id,
                navigation: self.navigation_revision,
                sequence: seq,
            },
        );
        InsertionToken(tid)
    }

    /// Inserts an asynchronously confirmed marker at a previously reserved boundary.
    pub fn insert_marker_at(&mut self, token: InsertionToken, marker: &str, now_ms: u64) -> bool {
        let Some(point) = self.insertion_points.get(&token.0).cloned() else {
            return false;
        };
        if marker.is_empty()
            || self.has_marker(marker)
            || point.navigation != self.navigation_revision
            || self.limit < 1
        {
            return false;
        }
        let mut index = match point.previous_id {
            Some(prev_id) => match self.undos.iter().position(|e| e.entry_id == prev_id) {
                Some(pos) => pos + 1,
                None => return false,
            },
            None => 0,
        };
        while index < self.undos.len() {
            let Some(ref ins) = self.undos[index].insertion else {
                break;
            };
            if ins.previous_id == point.previous_id && ins.sequence < point.sequence {
                index += 1;
            } else {
                break;
            }
        }
        if index == 0 && self.undos.len() >= self.limit {
            return false;
        }
        let id = self.alloc_entry_id();
        self.undos.insert(
            index,
            Entry {
                entry_id: id,
                items: Vec::new(),
                before: None,
                after: None,
                tag: None,
                marker: Some(marker.to_owned()),
                time_ms: now_ms,
                insertion: Some(InsertionMeta {
                    previous_id: point.previous_id,
                    sequence: point.sequence,
                }),
            },
        );
        self.redos.clear();
        if self.undos.len() > self.limit {
            self.undos.remove(0);
        }
        self.revision_value += 1;
        self.insertion_points.remove(&token.0);
        true
    }

    /// Copies identifier remappings from another `UndoManager`.
    pub fn share_remappings<T>(&mut self, other: &UndoManager<T>) {
        self.remap = other.remap.clone();
    }

    /// Moves an external marker between undo and redo stacks after owner applies the inverse.
    pub fn move_marker(&mut self, redo: bool, marker: &str) -> bool {
        let (from, to) = if redo {
            (&mut self.redos, &mut self.undos)
        } else {
            (&mut self.undos, &mut self.redos)
        };
        if from.last().and_then(|e| e.marker.as_deref()) != Some(marker) {
            return false;
        }
        let entry = from.pop().unwrap();
        to.push(entry);
        self.revision_value += 1;
        self.navigation_revision += 1;
        true
    }

    /// Drops an explicitly discarded external marker without changing the document.
    pub fn discard_marker(&mut self, redo: bool, marker: &str, expected_revision: u64) -> bool {
        if self.revision_value != expected_revision {
            return false;
        }
        let stack = if redo { &mut self.redos } else { &mut self.undos };
        if stack.last().and_then(|e| e.marker.as_deref()) != Some(marker) {
            return false;
        }
        stack.pop();
        self.revision_value += 1;
        self.navigation_revision += 1;
        true
    }

    /// Follows the remap chain to the live `OpId`.
    pub fn map_id(&self, id: OpId) -> OpId {
        let mut cur = id;
        for _ in 0..1000 {
            match self.remap.get(&cur) {
                Some(&next) => cur = next,
                None => return cur,
            }
        }
        cur
    }

    /// Records a local transaction's items. Consecutive entries with the same `tag` merge within `merge_window_ms`.
    pub fn record(
        &mut self,
        items: &[UndoItem],
        before: Option<S>,
        after: Option<S>,
        tag: Option<&str>,
        now_ms: u64,
    ) {
        if items.is_empty() {
            return;
        }
        self.revision_value += 1;
        self.redos.clear();
        if let Some(t) = tag {
            if let Some(last) = self.undos.last_mut() {
                if last.tag.as_deref() == Some(t)
                    && now_ms.saturating_sub(last.time_ms) < self.merge_window_ms
                {
                    last.items.extend(items.iter().cloned());
                    last.after = after;
                    last.time_ms = now_ms;
                    return;
                }
            }
        }
        let id = self.alloc_entry_id();
        self.undos.push(Entry {
            entry_id: id,
            items: items.to_vec(),
            before,
            after,
            tag: tag.map(str::to_owned),
            marker: None,
            time_ms: now_ms,
            insertion: None,
        });
        if self.undos.len() > self.limit {
            self.undos.remove(0);
        }
    }

    /// Stops merging into the last entry (e.g., on caret jump).
    pub fn seal(&mut self) {
        if let Some(last) = self.undos.last_mut() {
            if last.tag.is_some() {
                last.tag = None;
                self.revision_value += 1;
            }
        }
    }

    /// Serializes local undo/redo entries and `OpId` remappings for persistence.
    pub fn export_state(&self, options: ExportUndoOptions<'_>) -> UndoManagerSnapshot {
        let pick = |list: &[Entry<S>], cap: usize| -> Vec<SerializedUndoEntry> {
            let mut kept = Vec::new();
            for entry in list {
                if let Some(ref marker) = entry.marker {
                    if options.allow_marker.is_some_and(|f| f(marker)) {
                        kept.push(SerializedUndoEntry {
                            items: Vec::new(),
                            marker: Some(marker.clone()),
                        });
                    }
                } else if !entry.items.is_empty() {
                    kept.push(SerializedUndoEntry {
                        items: entry.items.clone(),
                        marker: None,
                    });
                }
            }
            if cap == 0 {
                Vec::new()
            } else if kept.len() > cap {
                kept.split_off(kept.len() - cap)
            } else {
                kept
            }
        };
        let mut remap: Vec<(String, OpId)> = self
            .remap
            .iter()
            .map(|(&k, &v)| (id_key(k), v))
            .collect();
        remap.sort_by(|a, b| a.0.cmp(&b.0));
        UndoManagerSnapshot {
            v: 1,
            undos: pick(&self.undos, options.max_undos),
            redos: pick(&self.redos, options.max_redos),
            remap,
        }
    }

    /// Restores a validated snapshot after reload.
    pub fn import_state(
        &mut self,
        snapshot: &UndoManagerSnapshot,
        allow_marker: Option<&dyn Fn(&str) -> bool>,
    ) -> bool {
        if snapshot.v != 1 {
            return false;
        }
        let mut parse_stack = |entries: &[SerializedUndoEntry]| -> Option<Vec<Entry<S>>> {
            let mut out = Vec::new();
            for item in entries {
                if let Some(ref marker) = item.marker {
                    if marker.is_empty() {
                        return None;
                    }
                    if !allow_marker.is_some_and(|f| f(marker)) {
                        continue;
                    }
                    let id = self.alloc_entry_id();
                    out.push(Entry {
                        entry_id: id,
                        items: Vec::new(),
                        before: None,
                        after: None,
                        tag: None,
                        marker: Some(marker.clone()),
                        time_ms: 0,
                        insertion: None,
                    });
                } else {
                    if item.items.is_empty() || !item.items.iter().all(valid_undo_item) {
                        return None;
                    }
                    let id = self.alloc_entry_id();
                    out.push(Entry {
                        entry_id: id,
                        items: item.items.clone(),
                        before: None,
                        after: None,
                        tag: None,
                        marker: None,
                        time_ms: 0,
                        insertion: None,
                    });
                }
            }
            if out.len() > self.limit {
                let drop = out.len() - self.limit;
                out.drain(0..drop);
            }
            Some(out)
        };
        let Some(undos) = parse_stack(&snapshot.undos) else {
            return false;
        };
        let Some(redos) = parse_stack(&snapshot.redos) else {
            return false;
        };
        let mut remaps = HashMap::new();
        for (k_str, v) in &snapshot.remap {
            let Some(k) = crate::id::parse_key(k_str) else {
                return false;
            };
            if v.client > MAX_SAFE_INT || v.clock > MAX_SAFE_INT {
                return false;
            }
            remaps.insert(k, *v);
        }
        self.undos = undos;
        self.redos = redos;
        self.remap = remaps;
        self.revision_value += 1;
        self.navigation_revision += 1;
        true
    }

    /// Validates and imports a raw JSON snapshot value (matching TS `importState`).
    pub fn import_state_json(
        &mut self,
        value: &Value,
        allow_marker: Option<&dyn Fn(&str) -> bool>,
    ) -> bool {
        let Ok(snap) = serde_json::from_value::<UndoManagerSnapshot>(value.clone()) else {
            return false;
        };
        self.import_state(&snap, allow_marker)
    }

    /// Previews an undo or redo step on a cloned `Doc` without modifying `self` or `doc`.
    pub fn preview(&self, doc: &Doc, redo: bool) -> Result<Option<UndoStepResult<S>>, CollabError>
    where
        S: Clone,
    {
        let mut copy = self.clone();
        let mut doc_copy = doc.clone();
        if redo {
            copy.redo(&mut doc_copy)
        } else {
            copy.undo(&mut doc_copy)
        }
    }

    /// Undoes the latest local entry against `doc`.
    pub fn undo(&mut self, doc: &mut Doc) -> Result<Option<UndoStepResult<S>>, CollabError>
    where
        S: Clone,
    {
        self.step(doc, false)
    }

    /// Redoes the latest undone entry against `doc`.
    pub fn redo(&mut self, doc: &mut Doc) -> Result<Option<UndoStepResult<S>>, CollabError>
    where
        S: Clone,
    {
        self.step(doc, true)
    }

    fn step(&mut self, doc: &mut Doc, is_redo: bool) -> Result<Option<UndoStepResult<S>>, CollabError>
    where
        S: Clone,
    {
        let has_marker = if is_redo {
            self.redos.last().is_some_and(|e| e.marker.is_some())
        } else {
            self.undos.last().is_some_and(|e| e.marker.is_some())
        };
        if has_marker {
            return Ok(None);
        }
        let Some(e) = (if is_redo {
            self.redos.pop()
        } else {
            self.undos.pop()
        }) else {
            return Ok(None);
        };
        self.revision_value += 1;
        self.navigation_revision += 1;
        let mut tx = Tx::new(doc);
        let mut inverse = Vec::new();
        for item in e.items.iter().rev() {
            if let Some(inv) = self.invert(&mut tx, item)? {
                inverse.push(inv);
            }
        }
        let ops = tx.ops;
        let selection = if is_redo {
            e.after.clone()
        } else {
            e.before.clone()
        };
        let pushed_id = self.alloc_entry_id();
        let entry = Entry {
            entry_id: pushed_id,
            items: inverse,
            before: e.before,
            after: e.after,
            tag: None,
            marker: None,
            time_ms: 0,
            insertion: None,
        };
        if is_redo {
            self.undos.push(entry);
        } else {
            self.redos.push(entry);
        }
        Ok(Some(UndoStepResult { ops, selection }))
    }

    fn alive(&self, doc: &Doc, block: OpId) -> Option<OpId> {
        let b = self.map_id(block);
        if doc.has_block(b) {
            Some(b)
        } else {
            None
        }
    }

    /// `true` when the register no longer holds the write that is being undone.
    fn overwritten(&self, at: Option<OpId>, cur: Option<OpId>) -> bool {
        at.is_some_and(|at| cur != Some(self.map_id(at)))
    }

    /// Records that `new` brought back the value once written by `old`, so older
    /// entries on the stack still recognize it as their own write.
    fn restored(&mut self, old: Option<OpId>, new: Option<OpId>) {
        if let (Some(old), Some(new)) = (old.map(|id| self.map_id(id)), new) {
            if old != new {
                self.remap.insert(old, new);
            }
        }
    }

    fn invert(&mut self, tx: &mut Tx<'_>, it: &UndoItem) -> Result<Option<UndoItem>, CollabError> {
        match it {
            UndoItem::Ins { block, chars } => {
                let Some(block) = self.alive(tx.doc, *block) else {
                    return Ok(None);
                };
                let ids = tx.doc.visible_ids(block)?;
                let pos: HashMap<OpId, usize> =
                    ids.into_iter().enumerate().map(|(i, id)| (id, i)).collect();
                let mut idx: Vec<usize> = chars
                    .iter()
                    .filter_map(|&c| pos.get(&self.map_id(c)).copied())
                    .collect();
                if idx.is_empty() {
                    return Ok(None);
                }
                idx.sort_unstable();
                let before = tx.items.len();
                let mut j = idx.len() as isize - 1;
                while j >= 0 {
                    let ju = j as usize;
                    let mut k = ju;
                    while k > 0 && idx[k - 1] == idx[k] - 1 {
                        k -= 1;
                    }
                    tx.delete(block, idx[k], idx[ju] + 1)?;
                    j = k as isize - 1;
                }
                let mut dels: Vec<UndoItem> = tx.items[before..].to_vec();
                dels.reverse();
                let mut after = None;
                let mut all_chars = Vec::new();
                let mut all_text = Vec::new();
                let mut all_marks = Vec::new();
                for (di, d) in dels.into_iter().enumerate() {
                    if let UndoItem::Del {
                        after: d_after,
                        chars,
                        text,
                        marks,
                        ..
                    } = d
                    {
                        if di == 0 {
                            after = d_after;
                        }
                        all_chars.extend(chars);
                        all_text.extend(text);
                        all_marks.extend(marks);
                    }
                }
                Ok(Some(UndoItem::Del {
                    block,
                    after,
                    chars: all_chars,
                    text: all_text,
                    marks: all_marks,
                }))
            }
            UndoItem::Del {
                block,
                after,
                chars,
                text,
                marks,
            } => {
                let Some(block) = self.alive(tx.doc, *block) else {
                    return Ok(None);
                };
                if chars.is_empty() {
                    return Ok(None);
                }
                // Each character goes back to where its tombstone sits, so text
                // others typed inside the deleted range keeps its place.
                let mapped: Vec<OpId> = chars.iter().map(|&c| self.map_id(c)).collect();
                let offsets = match tx.doc.visible_offsets(block, &mapped)? {
                    Some(offsets) => offsets,
                    None => {
                        let index = after.map_or(0, |a| {
                            let char_id = self.map_id(a);
                            tx.doc.resolve_anchor(block, Anchor { char_id, side: 1 })
                        });
                        vec![index; chars.len()]
                    }
                };
                let mut fresh = vec![ROOT; chars.len()];
                let mut end = chars.len();
                while end > 0 {
                    let index = offsets[end - 1];
                    let start = offsets[..end].iter().rposition(|&o| o != index).map_or(0, |p| p + 1);
                    let run = start..end;
                    end = start;
                    let joined: String = text[run.clone()].iter().map(String::as_str).collect();
                    let Some(op) = tx.doc.insert_text(block, index, &joined)? else {
                        continue;
                    };
                    let base = op.id();
                    tx.ops.push(op);
                    for (i, q) in run.clone().enumerate() {
                        fresh[q] = OpId {
                            client: base.client,
                            clock: base.clock + i as u64,
                        };
                        self.remap.insert(mapped[q], fresh[q]);
                    }
                    let rec = reconcile_marks(tx.doc, block, index, &marks[run])?;
                    tx.ops.extend(rec);
                }
                Ok(Some(UndoItem::Ins {
                    block,
                    chars: fresh,
                }))
            }
            UndoItem::Mark {
                block,
                chars,
                key,
                prev,
            } => {
                let Some(block) = self.alive(tx.doc, *block) else {
                    return Ok(None);
                };
                let ids = tx.doc.visible_ids(block)?;
                let pos: HashMap<OpId, usize> = ids
                    .iter()
                    .enumerate()
                    .map(|(i, &id)| (id, i))
                    .collect();
                let rich = tx.doc.rich_chars(block)?;
                let mut targets: Vec<(usize, Option<&str>)> = chars
                    .iter()
                    .zip(prev.iter())
                    .filter_map(|(&c, v)| pos.get(&self.map_id(c)).map(|&i| (i, v.as_deref())))
                    .collect();
                targets.sort_by_key(|&(i, _)| i);

                let mut out_chars = Vec::new();
                let mut out_prev = Vec::new();
                let mut s = 0usize;
                while s < targets.len() {
                    let mut e = s + 1;
                    while e < targets.len()
                        && targets[e].0 == targets[e - 1].0 + 1
                        && targets[e].1 == targets[s].1
                    {
                        e += 1;
                    }
                    for &(idx, _) in &targets[s..e] {
                        out_chars.push(ids[idx]);
                        out_prev.push(rich[idx].marks.get(key).cloned());
                    }
                    if let Some(op) =
                        tx.doc
                            .format(block, targets[s].0, targets[e - 1].0 + 1, key, targets[s].1, None)?
                    {
                        tx.ops.push(op);
                    }
                    s = e;
                }
                if out_chars.is_empty() {
                    Ok(None)
                } else {
                    Ok(Some(UndoItem::Mark {
                        block,
                        chars: out_chars,
                        key: key.clone(),
                        prev: out_prev,
                    }))
                }
            }
            UndoItem::Prop {
                block,
                key,
                prev,
                at,
                prev_at,
            } => {
                let Some(block) = self.alive(tx.doc, *block) else {
                    return Ok(None);
                };
                let cur_at = tx.doc.prop_version(block, key)?;
                if self.overwritten(*at, cur_at) {
                    return Ok(None);
                }
                let info = tx.doc.block_info(block)?;
                let cur = if key == "type" {
                    info.block_type
                } else {
                    info.props.get(key).cloned().unwrap_or_default()
                };
                let mut new_at = cur_at;
                if cur != *prev {
                    let op = tx.doc.set_prop(block, key, prev)?;
                    new_at = Some(op.id());
                    tx.ops.push(op);
                }
                self.restored(*prev_at, new_at);
                Ok(Some(UndoItem::Prop {
                    block,
                    key: key.clone(),
                    prev: cur,
                    at: new_at,
                    prev_at: cur_at,
                }))
            }
            UndoItem::Create { block } => {
                let Some(block) = self.alive(tx.doc, *block) else {
                    return Ok(None);
                };
                let snap = snapshot_block(tx.doc, block)?;
                let op = tx.doc.delete_block(block)?;
                tx.ops.push(op);
                Ok(Some(UndoItem::BDel { snap }))
            }
            UndoItem::BDel { snap } => {
                let parent = if snap.parent == ROOT {
                    ROOT
                } else {
                    self.alive(tx.doc, snap.parent).unwrap_or(ROOT)
                };
                let after = snap.after.and_then(|a| self.alive(tx.doc, a));
                let idx = index_after(tx.doc, parent, after);
                let op = tx.doc.create_block(&snap.block_type, parent, idx)?;
                let new_block = op.id();
                tx.ops.push(op);
                let mapped_block = self.map_id(snap.id);
                self.remap.insert(mapped_block, new_block);
                for (k, v) in &snap.props {
                    let p_op = tx.doc.set_prop(new_block, k, v)?;
                    tx.ops.push(p_op);
                }
                if !snap.text.is_empty() {
                    let joined: String = snap.text.iter().map(String::as_str).collect();
                    if let Some(ins) = tx.doc.insert_text(new_block, 0, &joined)? {
                        let base = ins.id();
                        tx.ops.push(ins);
                        for (i, &old_c) in snap.chars.iter().enumerate() {
                            let mapped_c = self.map_id(old_c);
                            self.remap.insert(
                                mapped_c,
                                OpId {
                                    client: base.client,
                                    clock: base.clock + i as u64,
                                },
                            );
                        }
                        let mark_ops = apply_marks(tx.doc, new_block, 0, &snap.marks)?;
                        tx.ops.extend(mark_ops);
                    }
                }
                Ok(Some(UndoItem::Create { block: new_block }))
            }
            UndoItem::Move {
                block,
                parent,
                after,
                at,
                prev_at,
            } => {
                let Some(block) = self.alive(tx.doc, *block) else {
                    return Ok(None);
                };
                let cur_at = Some(tx.doc.block_location(block)?.version);
                if self.overwritten(*at, cur_at) {
                    return Ok(None);
                }
                let (cur_parent, cur_after) = prev_sibling(tx.doc, block)?;
                let target_parent = self.alive(tx.doc, *parent).unwrap_or(ROOT);
                let target_after = after.and_then(|a| self.alive(tx.doc, a));
                let idx = index_after(tx.doc, target_parent, target_after);
                let op = tx.doc.move_block(block, target_parent, idx)?;
                let new_at = Some(op.id());
                tx.ops.push(op);
                self.restored(*prev_at, new_at);
                Ok(Some(UndoItem::Move {
                    block,
                    parent: cur_parent,
                    after: cur_after,
                    at: new_at,
                    prev_at: cur_at,
                }))
            }
        }
    }
}

fn valid_op_id(id: OpId) -> bool {
    id.client <= MAX_SAFE_INT && id.clock <= MAX_SAFE_INT
}

fn valid_undo_item(it: &UndoItem) -> bool {
    match it {
        UndoItem::Ins { block, chars } => {
            valid_op_id(*block) && chars.iter().copied().all(valid_op_id)
        }
        UndoItem::Del {
            block,
            after,
            chars,
            text,
            marks,
        } => {
            valid_op_id(*block)
                && after.is_none_or(valid_op_id)
                && chars.iter().copied().all(valid_op_id)
                && chars.len() == text.len()
                && chars.len() == marks.len()
        }
        UndoItem::Mark {
            block,
            chars,
            prev,
            ..
        } => {
            valid_op_id(*block)
                && chars.iter().copied().all(valid_op_id)
                && chars.len() == prev.len()
        }
        UndoItem::Prop {
            block, at, prev_at, ..
        } => valid_op_id(*block) && at.is_none_or(valid_op_id) && prev_at.is_none_or(valid_op_id),
        UndoItem::Create { block } => valid_op_id(*block),
        UndoItem::BDel { snap } => {
            valid_op_id(snap.id)
                && valid_op_id(snap.parent)
                && snap.after.is_none_or(valid_op_id)
                && snap.chars.iter().copied().all(valid_op_id)
                && snap.chars.len() == snap.text.len()
                && snap.chars.len() == snap.marks.len()
        }
        UndoItem::Move {
            block,
            parent,
            after,
            at,
            prev_at,
        } => {
            valid_op_id(*block)
                && valid_op_id(*parent)
                && [after, at, prev_at].iter().all(|id| id.is_none_or(valid_op_id))
        }
    }
}
