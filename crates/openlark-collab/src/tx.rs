//! Local edit transaction builder (`Tx`) that applies operations to `Doc`,
//! collects emitted ops for network sync, and records inverse `UndoItem`s.

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};

use crate::doc::Doc;
use crate::error::CollabError;
use crate::id::{OpId, ROOT};
use crate::ops::Op;

/// Everything needed to recreate a deleted block on undo/redo.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BlockSnap {
    pub id: OpId,
    #[serde(rename = "type")]
    pub block_type: String,
    pub props: BTreeMap<String, String>,
    pub chars: Vec<OpId>,
    pub text: Vec<String>,
    pub marks: Vec<BTreeMap<String, String>>,
    pub parent: OpId,
    pub after: Option<OpId>,
}

/// An undoable change expressed against stable `OpId`s rather than indices.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "k", rename_all = "lowercase")]
pub enum UndoItem {
    Ins {
        block: OpId,
        chars: Vec<OpId>,
    },
    Del {
        block: OpId,
        after: Option<OpId>,
        chars: Vec<OpId>,
        text: Vec<String>,
        marks: Vec<BTreeMap<String, String>>,
    },
    Mark {
        block: OpId,
        chars: Vec<OpId>,
        key: String,
        prev: Vec<Option<String>>,
    },
    Prop {
        block: OpId,
        key: String,
        prev: String,
        /// The write being undone. Undo is skipped once somebody else overwrote it.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        at: Option<OpId>,
        /// The write it replaced, which undo brings back.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        prev_at: Option<OpId>,
    },
    Create {
        block: OpId,
    },
    BDel {
        snap: BlockSnap,
    },
    Move {
        block: OpId,
        parent: OpId,
        after: Option<OpId>,
        /// The move being undone; see `Prop::at`.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        at: Option<OpId>,
        /// The placement it replaced.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        prev_at: Option<OpId>,
    },
}

/// Child index just after `after` among `parent`'s children (`0` when `None`, end if unknown).
pub fn index_after(doc: &Doc, parent: OpId, after: Option<OpId>) -> usize {
    let Some(after_id) = after else {
        return 0;
    };
    let kids = doc.children_of(parent);
    match kids.iter().position(|&k| k == after_id) {
        Some(i) => i + 1,
        None => kids.len(),
    }
}

pub(crate) fn prev_sibling(doc: &Doc, block: OpId) -> Result<(OpId, Option<OpId>), CollabError> {
    let info = doc.block_info(block)?;
    let kids = doc.children_of(info.parent);
    let pos = kids.iter().position(|&k| k == block);
    let after = pos.and_then(|i| if i > 0 { Some(kids[i - 1]) } else { None });
    Ok((info.parent, after))
}

/// Captures a snapshot of a live block for `bdel` / `create` undo inversion.
pub fn snapshot_block(doc: &mut Doc, block: OpId) -> Result<BlockSnap, CollabError> {
    let info = doc.block_info(block)?;
    let (parent, after) = prev_sibling(doc, block)?;
    let rich = doc.rich_chars(block)?;
    let chars = doc.visible_ids(block)?;
    Ok(BlockSnap {
        id: block,
        block_type: info.block_type,
        props: info.props,
        chars,
        text: rich.iter().map(|r| r.ch.to_string()).collect(),
        marks: rich.into_iter().map(|r| r.marks).collect(),
        parent,
        after,
    })
}

/// Applies per-character marks to a freshly inserted run `[from, from + marks.len())`.
pub fn apply_marks(
    doc: &mut Doc,
    block: OpId,
    from: usize,
    marks: &[BTreeMap<String, String>],
) -> Result<Vec<Op>, CollabError> {
    let mut ops = Vec::new();
    let mut keys = BTreeSet::new();
    for m in marks {
        for k in m.keys() {
            keys.insert(k.as_str());
        }
    }
    let owned_keys: Vec<String> = keys.into_iter().map(str::to_owned).collect();
    for key in owned_keys {
        let mut i = 0;
        while i < marks.len() {
            let v = marks[i].get(&key).map(String::as_str);
            let mut j = i + 1;
            while j < marks.len() && marks[j].get(&key).map(String::as_str) == v {
                j += 1;
            }
            if let Some(val) = v {
                if let Some(op) = doc.format(block, from + i, from + j, &key, Some(val), None)? {
                    ops.push(op);
                }
            }
            i = j;
        }
    }
    Ok(ops)
}

/// Makes characters `[from, from + want.len())` carry exactly the marks in `want`.
pub fn reconcile_marks(
    doc: &mut Doc,
    block: OpId,
    from: usize,
    want: &[BTreeMap<String, String>],
) -> Result<Vec<Op>, CollabError> {
    let rich = doc.rich_chars(block)?;
    let end = from.saturating_add(want.len()).min(rich.len());
    let have = if from < rich.len() {
        &rich[from..end]
    } else {
        &[]
    };
    let mut keys = BTreeSet::new();
    for h in have {
        for k in h.marks.keys() {
            keys.insert(k.as_str());
        }
    }
    for w in want {
        for k in w.keys() {
            keys.insert(k.as_str());
        }
    }
    let owned_keys: Vec<String> = keys.into_iter().map(str::to_owned).collect();
    let mut ops = Vec::new();
    for key in owned_keys {
        let mut i = 0;
        while i < want.len() {
            let v = want[i].get(&key).map(String::as_str);
            let mut j = i + 1;
            while j < want.len() && want[j].get(&key).map(String::as_str) == v {
                j += 1;
            }
            let differs = (i..j).any(|q| {
                let cur = have.get(q).and_then(|h| h.marks.get(&key)).map(String::as_str);
                cur != v
            });
            if differs {
                if let Some(op) = doc.format(block, from + i, from + j, &key, v, None)? {
                    ops.push(op);
                }
            }
            i = j;
        }
    }
    Ok(ops)
}

/// Local edit transaction over a `Doc`.
pub struct Tx<'a> {
    pub doc: &'a mut Doc,
    pub ops: Vec<Op>,
    pub items: Vec<UndoItem>,
}

impl<'a> Tx<'a> {
    pub fn new(doc: &'a mut Doc) -> Self {
        Self {
            doc,
            ops: Vec::new(),
            items: Vec::new(),
        }
    }

    fn push_opt(&mut self, op: Option<Op>) {
        if let Some(o) = op {
            self.ops.push(o);
        }
    }

    /// Inserts `text` at `index` with optional uniform marks, returning inserted codepoint count.
    pub fn insert(
        &mut self,
        block: OpId,
        index: usize,
        text: &str,
        marks: Option<&BTreeMap<String, String>>,
    ) -> Result<usize, CollabError> {
        let Some(op) = self.doc.insert_text(block, index, text)? else {
            return Ok(0);
        };
        let base_id = op.id();
        self.ops.push(op);
        let n = text.chars().count();
        let chars: Vec<OpId> = (0..n)
            .map(|i| OpId {
                client: base_id.client,
                clock: base_id.clock + i as u64,
            })
            .collect();
        self.items.push(UndoItem::Ins { block, chars });
        if let Some(uniform) = marks {
            let want = vec![uniform.clone(); n];
            let rec_ops = reconcile_marks(self.doc, block, index, &want)?;
            self.ops.extend(rec_ops);
        }
        Ok(n)
    }

    /// Inserts `text` at `index` and reconciles per-character marks.
    pub fn insert_with_per_char_marks(
        &mut self,
        block: OpId,
        index: usize,
        text: &str,
        marks: &[BTreeMap<String, String>],
    ) -> Result<usize, CollabError> {
        let Some(op) = self.doc.insert_text(block, index, text)? else {
            return Ok(0);
        };
        let base_id = op.id();
        self.ops.push(op);
        let n = text.chars().count();
        let chars: Vec<OpId> = (0..n)
            .map(|i| OpId {
                client: base_id.client,
                clock: base_id.clock + i as u64,
            })
            .collect();
        self.items.push(UndoItem::Ins { block, chars });
        let rec_ops = reconcile_marks(self.doc, block, index, marks)?;
        self.ops.extend(rec_ops);
        Ok(n)
    }

    /// Deletes visible characters `[from, to)` from `block`.
    pub fn delete(&mut self, block: OpId, from: usize, to: usize) -> Result<(), CollabError> {
        if to <= from {
            return Ok(());
        }
        let ids = self.doc.visible_ids(block)?;
        let rich = self.doc.rich_chars(block)?;
        let after = if from > 0 { Some(ids[from - 1]) } else { None };
        self.items.push(UndoItem::Del {
            block,
            after,
            chars: ids[from..to].to_vec(),
            text: rich[from..to].iter().map(|r| r.ch.to_string()).collect(),
            marks: rich[from..to].iter().map(|r| r.marks.clone()).collect(),
        });
        let del_ops = self.doc.delete_text(block, from, to - from)?;
        self.ops.extend(del_ops);
        Ok(())
    }

    /// Formats visible characters `[from, to)` with `key` -> `value` (`None` removes mark).
    pub fn format(
        &mut self,
        block: OpId,
        from: usize,
        to: usize,
        key: &str,
        value: Option<&str>,
    ) -> Result<(), CollabError> {
        if to <= from {
            return Ok(());
        }
        let ids = self.doc.visible_ids(block)?[from..to].to_vec();
        let rich = self.doc.rich_chars(block)?;
        let prev: Vec<Option<String>> = rich[from..to]
            .iter()
            .map(|r| r.marks.get(key).cloned())
            .collect();
        if prev.iter().all(|p| p.as_deref() == value) {
            return Ok(());
        }
        self.items.push(UndoItem::Mark {
            block,
            chars: ids,
            key: key.to_owned(),
            prev,
        });
        let op = self.doc.format(block, from, to, key, value, None)?;
        self.push_opt(op);
        Ok(())
    }

    /// Sets property `key` on `block` to `value`; `fallback` is the prior value if absent.
    pub fn set_prop(
        &mut self,
        block: OpId,
        key: &str,
        value: &str,
        fallback: &str,
    ) -> Result<(), CollabError> {
        let info = self.doc.block_info(block)?;
        let prev = if key == "type" {
            info.block_type
        } else {
            info.props
                .get(key)
                .cloned()
                .unwrap_or_else(|| fallback.to_owned())
        };
        if prev == value {
            return Ok(());
        }
        let prev_at = self.doc.prop_version(block, key)?;
        let op = self.doc.set_prop(block, key, value)?;
        self.items.push(UndoItem::Prop {
            block,
            key: key.to_owned(),
            prev,
            at: Some(op.id()),
            prev_at,
        });
        self.ops.push(op);
        Ok(())
    }

    /// Creates a block after `after` (`None` = first) under `parent`.
    pub fn create(
        &mut self,
        block_type: &str,
        after: Option<OpId>,
        parent: OpId,
        props: &BTreeMap<String, String>,
    ) -> Result<OpId, CollabError> {
        let idx = index_after(self.doc, parent, after);
        let op = self.doc.create_block(block_type, parent, idx)?;
        let id = op.id();
        self.ops.push(op);
        for (k, v) in props {
            if !v.is_empty() {
                let p_op = self.doc.set_prop(id, k, v)?;
                self.ops.push(p_op);
            }
        }
        self.items.push(UndoItem::Create { block: id });
        Ok(id)
    }

    /// Creates a block at root with empty props.
    pub fn create_root(&mut self, block_type: &str, after: Option<OpId>) -> Result<OpId, CollabError> {
        self.create(block_type, after, ROOT, &BTreeMap::new())
    }

    /// Tombstones `block` and snapshots its contents for undo.
    pub fn delete_block(&mut self, block: OpId) -> Result<(), CollabError> {
        let snap = snapshot_block(self.doc, block)?;
        self.items.push(UndoItem::BDel { snap });
        let op = self.doc.delete_block(block)?;
        self.ops.push(op);
        Ok(())
    }

    /// Moves `block` after `after` (`None` = first) under `parent`.
    pub fn move_block(
        &mut self,
        block: OpId,
        after: Option<OpId>,
        parent: OpId,
    ) -> Result<(), CollabError> {
        let (from_parent, from_after) = prev_sibling(self.doc, block)?;
        if from_parent == parent && from_after == after {
            return Ok(());
        }
        if after == Some(block) {
            return Ok(());
        }
        let prev_at = self.doc.block_location(block)?.version;
        let idx = index_after(self.doc, parent, after);
        let op = self.doc.move_block(block, parent, idx)?;
        self.items.push(UndoItem::Move {
            block,
            parent: from_parent,
            after: from_after,
            at: Some(op.id()),
            prev_at: Some(prev_at),
        });
        self.ops.push(op);
        Ok(())
    }
}
