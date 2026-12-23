//! Collaborative document replica (`Doc`), Fugue text RGA, Peritext marks,
//! binary state v1/v2 codec, GC barriers, read-only projection, and snapshot restore.

use std::collections::{BTreeMap, HashMap, HashSet};

use serde::{Deserialize, Serialize};

use crate::encoding::{Reader, Writer, MAGIC};
use crate::error::CollabError;
use crate::fracindex::{is_valid_key, mint_key};
use crate::id::{cmp_id, id_key, parse_key, Anchor, OpId, Side, END_ANCHOR, MAX_SAFE_INT, ROOT};
use crate::ops::Op;

/// State blob tag byte: `0x4a 0x53 <version>`.
pub const STATE_TAG: u8 = 0x53;

/// State format version without table payloads.
pub const STATE_VERSION_V1: u8 = 1;

/// State format version with experimental-table payloads.
pub const STATE_VERSION_V2: u8 = 2;

/// Marks that expand when text is typed immediately after their end (Peritext expand rules).
pub const EXPANDING_MARKS: [&str; 5] = ["bold", "italic", "underline", "strike", "color"];

/// Returns `true` if `key` follows Peritext expanding-mark rules.
pub fn is_expanding_mark(key: &str) -> bool {
    EXPANDING_MARKS.contains(&key)
}

#[derive(Debug, Clone)]
struct CharNode {
    id: OpId,
    ch: char,
    deleted: bool,
    parent: Option<usize>,
    side: Side,
    left: Vec<usize>,
    right: Vec<usize>,
}

#[derive(Debug, Clone)]
struct Reg<T> {
    value: T,
    ts: OpId,
}

#[derive(Debug, Clone)]
struct MarkRec {
    id: OpId,
    key: String,
    value: Option<String>,
    start: Anchor,
    end: Anchor,
}

#[derive(Debug, Clone)]
struct Block {
    id: OpId,
    loc: Reg<(OpId, String)>,
    props: BTreeMap<String, Reg<String>>,
    deleted: bool,
    nodes: Vec<CharNode>,
    chars: HashMap<OpId, usize>,
    marks: Vec<MarkRec>,
    /// Cached traversal of all characters, tombstones included.
    order: Option<Vec<usize>>,
    /// `order` was read since it was last patched.
    order_used: bool,
}

impl Block {
    fn new(id: OpId, parent: OpId, pos: String) -> Self {
        let root = CharNode {
            id: ROOT,
            ch: '\0',
            deleted: true,
            parent: None,
            side: 1,
            left: Vec::new(),
            right: Vec::new(),
        };
        let mut chars = HashMap::new();
        chars.insert(ROOT, 0);
        Self {
            id,
            loc: Reg {
                value: (parent, pos),
                ts: id,
            },
            props: BTreeMap::new(),
            deleted: false,
            nodes: vec![root],
            chars,
            marks: Vec::new(),
            order: None,
            order_used: false,
        }
    }

    fn insert_sorted(&mut self, parent_idx: usize, side: Side, child_idx: usize) {
        let child_id = self.nodes[child_idx].id;
        let pos = {
            let list = if side == 0 {
                &self.nodes[parent_idx].left
            } else {
                &self.nodes[parent_idx].right
            };
            list.binary_search_by(|&existing_idx| cmp_id(self.nodes[existing_idx].id, child_id))
                .unwrap_or_else(|e| e)
        };
        let list = if side == 0 {
            &mut self.nodes[parent_idx].left
        } else {
            &mut self.nodes[parent_idx].right
        };
        list.insert(pos, child_idx);
    }

    fn remove_child_link(&mut self, parent_idx: usize, side: Side, child_idx: usize) {
        let list = if side == 0 {
            &mut self.nodes[parent_idx].left
        } else {
            &mut self.nodes[parent_idx].right
        };
        if let Some(pos) = list.iter().position(|&idx| idx == child_idx) {
            list.remove(pos);
        }
    }

    /// Adds a freshly linked run (each character the right child of the previous one)
    /// to the cached order, which costs far less than traversing a long block again.
    /// If nobody read the order since the last run, it is dropped instead: during a
    /// bulk load one traversal at the end is cheaper than patching for every op.
    fn patch_order(&mut self, run: std::ops::Range<usize>) {
        let Some(mut order) = self.order.take().filter(|_| self.order_used) else {
            return;
        };
        self.order_used = false;
        let nodes = &self.nodes;
        let first = &nodes[run.start];
        let Some(parent) = first.parent else {
            return;
        };
        let siblings = if first.side == 0 {
            &nodes[parent].left
        } else {
            &nodes[parent].right
        };
        let Some(i) = siblings.iter().position(|&n| n == run.start) else {
            return;
        };
        let position = |node: usize| order.iter().position(|&n| n == node);
        let at = if let Some(&sibling) = siblings.get(i + 1) {
            let mut next = sibling;
            while let Some(&n) = nodes[next].left.first() {
                next = n;
            }
            position(next)
        } else if first.side == 0 {
            position(parent)
        } else {
            let mut prev = parent;
            if i > 0 {
                prev = siblings[i - 1];
                while let Some(&n) = nodes[prev].right.last() {
                    prev = n;
                }
            }
            if prev == 0 {
                // The root itself is not listed; without left children it precedes
                // everything.
                nodes[0].left.is_empty().then_some(0)
            } else {
                position(prev).map(|p| p + 1)
            }
        };
        if let Some(at) = at {
            order.splice(at..at, run);
            self.order = Some(order);
        }
    }

    fn full_order(&mut self) -> &[usize] {
        self.order_used = true;
        if self.order.is_none() {
            let mut out = Vec::with_capacity(self.chars.len().saturating_sub(1));
            // Iterative in-order traversal: left children, node, right children.
            let mut stack: Vec<(usize, bool)> = vec![(0, false)];
            while let Some((idx, visited_left)) = stack.pop() {
                if !visited_left {
                    stack.push((idx, true));
                    let left = &self.nodes[idx].left;
                    for &c in left.iter().rev() {
                        stack.push((c, false));
                    }
                } else {
                    if idx != 0 {
                        out.push(idx);
                    }
                    let right = &self.nodes[idx].right;
                    for &c in right.iter().rev() {
                        stack.push((c, false));
                    }
                }
            }
            self.order = Some(out);
        }
        self.order.as_deref().unwrap()
    }

    fn full_order_owned(&mut self) -> Vec<usize> {
        self.full_order().to_vec()
    }

    fn visible_indices(&mut self) -> Vec<usize> {
        self.full_order();
        let ord = self.order.as_deref().unwrap_or_default();
        ord.iter()
            .copied()
            .filter(|&idx| !self.nodes[idx].deleted)
            .collect()
    }

    fn compute_spans(&mut self) -> Vec<Span> {
        let ord = self.full_order_owned();
        if self.marks.is_empty() {
            let mut text = String::new();
            for &idx in &ord {
                let node = &self.nodes[idx];
                if !node.deleted {
                    text.push(node.ch);
                }
            }
            if text.is_empty() {
                return Vec::new();
            }
            return vec![Span {
                text,
                marks: BTreeMap::new(),
            }];
        }
        let mut char_pos = HashMap::with_capacity(ord.len());
        for (i, &idx) in ord.iter().enumerate() {
            char_pos.insert(self.nodes[idx].id, i as u64);
        }
        let slot = |a: Anchor| -> u64 {
            if a.side == 0 && a.char_id == ROOT {
                u64::MAX
            } else {
                let i = char_pos.get(&a.char_id).copied().unwrap_or(0);
                i * 4 + if a.side == 0 { 0 } else { 2 }
            }
        };
        let mut marks = self.marks.clone();
        marks.sort_by(|a, b| cmp_id(a.id, b.id));
        let resolved: Vec<(&MarkRec, u64, u64)> = marks
            .iter()
            .map(|m| (m, slot(m.start), slot(m.end)))
            .collect();

        let mut spans: Vec<Span> = Vec::new();
        for (i, &idx) in ord.iter().enumerate() {
            let node = &self.nodes[idx];
            if node.deleted {
                continue;
            }
            let p = (i as u64) * 4 + 1;
            let mut active: BTreeMap<&str, Option<&str>> = BTreeMap::new();
            for &(m, s, e) in &resolved {
                if s < p && p < e {
                    active.insert(m.key.as_str(), m.value.as_deref());
                }
            }
            let mut mk = BTreeMap::new();
            for (k, v) in active {
                if let Some(val) = v {
                    mk.insert(k.to_owned(), val.to_owned());
                }
            }
            if let Some(last) = spans.last_mut() {
                if last.marks == mk {
                    last.text.push(node.ch);
                    continue;
                }
            }
            let mut text = String::new();
            text.push(node.ch);
            spans.push(Span { text, marks: mk });
        }
        spans
    }

    fn view(&mut self, parent_key: String) -> BlockView {
        let mut props = BTreeMap::new();
        for (k, v) in &self.props {
            if k != "type" {
                props.insert(k.clone(), v.value.clone());
            }
        }
        let block_type = self
            .props
            .get("type")
            .map(|r| r.value.clone())
            .unwrap_or_default();
        let spans = self.compute_spans();
        BlockView {
            id: id_key(self.id),
            parent: parent_key,
            block_type,
            props,
            spans,
        }
    }
}

/// A contiguous run of visible characters sharing identical formatting marks.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Span {
    pub text: String,
    pub marks: BTreeMap<String, String>,
}

/// Materialized view of a single visible block.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BlockView {
    pub id: String,
    pub parent: String,
    #[serde(rename = "type")]
    pub block_type: String,
    pub props: BTreeMap<String, String>,
    pub spans: Vec<Span>,
}

/// Deterministic materialized view of the entire document.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DocView {
    pub blocks: Vec<BlockView>,
}

/// Type, properties, and parent of a live block.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BlockInfo {
    pub block_type: String,
    pub props: BTreeMap<String, String>,
    pub parent: OpId,
}

/// Current location and winning LWW operation identity of a block.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BlockLocation {
    pub parent: OpId,
    pub pos: String,
    pub version: OpId,
}

/// A single visible character together with its active marks.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RichChar {
    pub ch: char,
    pub marks: BTreeMap<String, String>,
}

/// Live character and tombstone counts across all non-root blocks.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TombstoneStats {
    pub live_chars: usize,
    pub tombstones: usize,
}

/// Collaborative document replica: a block tree (LWW registers + move) where
/// every block owns a Fugue-style text RGA with Peritext-style marks.
#[derive(Debug, Clone)]
pub struct Doc {
    pub client: u64,
    clock: u64,
    blocks: HashMap<OpId, Block>,
    seen: HashSet<OpId>,
    tables: BTreeMap<OpId, Vec<Vec<u8>>>,
    pending: Vec<Op>,
}

impl Doc {
    /// Creates a new replica with a positive client ID (`1..=2^53-1`).
    pub fn new(client: u64) -> Result<Self, CollabError> {
        if client == 0 || client > MAX_SAFE_INT {
            return Err(CollabError::InvalidClientId(client));
        }
        Ok(Self::new_unchecked(client))
    }

    /// Creates a server/headless replica without a specific positive client ID (`client = 0`).
    pub fn new_server() -> Self {
        Self::new_unchecked(0)
    }

    fn new_unchecked(client: u64) -> Self {
        let mut blocks = HashMap::new();
        blocks.insert(ROOT, Block::new(ROOT, ROOT, String::new()));
        Self {
            client,
            clock: 0,
            blocks,
            seen: HashSet::new(),
            tables: BTreeMap::new(),
            pending: Vec::new(),
        }
    }

    /// Number of causally buffered operations waiting for dependencies.
    pub fn pending_count(&self) -> usize {
        self.pending.len()
    }

    /// IDs of causally buffered operations.
    pub fn pending_ids(&self) -> Vec<OpId> {
        self.pending.iter().map(Op::id).collect()
    }

    /// Highest Lamport clock observed or generated by this replica.
    pub fn lamport(&self) -> u64 {
        self.clock
    }

    /// Drops buffered ops that can never apply (used after resync). Returns count dropped.
    pub fn drop_pending(&mut self) -> usize {
        let n = self.pending.len();
        self.pending.clear();
        n
    }

    /// Returns `true` if this replica holds experimental-table (`ttable`) payloads.
    pub fn has_tables(&self) -> bool {
        self.tables.values().any(|list| !list.is_empty())
    }

    /// Applies a local or remote operation. Returns `true` if it was newly observed.
    pub fn apply(&mut self, op: Op) -> Result<bool, CollabError> {
        let id = op.id();
        let span = op.span().max(1);
        if id.clock > MAX_SAFE_INT || span - 1 > MAX_SAFE_INT - id.clock {
            return Err(CollabError::ClockOverflow);
        }
        self.clock = self.clock.max(id.clock + (span - 1));
        if self.seen.contains(&id) || self.pending.iter().any(|p| p.id() == id) {
            return Ok(false);
        }
        if !self.ready(&op) {
            self.pending.push(op);
            return Ok(true);
        }
        self.integrate(&op);
        let mut progress = true;
        while progress && !self.pending.is_empty() {
            progress = false;
            let mut i = 0;
            while i < self.pending.len() {
                if self.ready(&self.pending[i]) {
                    let p = self.pending.remove(i);
                    self.integrate(&p);
                    progress = true;
                } else {
                    i += 1;
                }
            }
        }
        Ok(true)
    }

    /// Validates and integrates an operation immediately without buffering.
    pub fn try_apply(&mut self, op: &Op) -> Result<(), CollabError> {
        self.validate_try_apply(op)?;
        self.integrate(op);
        Ok(())
    }

    fn is_structural_dup(&self, op: &Op) -> bool {
        match op {
            Op::BCreate { id, .. } => self.blocks.contains_key(id),
            Op::TIns { id, block, .. } => self
                .blocks
                .get(block)
                .is_some_and(|b| b.chars.contains_key(id)),
            Op::Mark { id, block, .. } => self
                .blocks
                .get(block)
                .is_some_and(|b| b.marks.iter().any(|m| m.id == *id)),
            _ => false,
        }
    }

    fn is_id_occupied(&self, id: OpId) -> bool {
        if id == ROOT {
            return false;
        }
        if self.blocks.contains_key(&id) {
            return true;
        }
        self.blocks.values().any(|b| b.chars.contains_key(&id))
    }

    fn validate_try_apply(&self, op: &Op) -> Result<(), CollabError> {
        let id = op.id();
        if self.seen.contains(&id) || self.is_structural_dup(op) {
            return Err(CollabError::SyncProtocol("duplicate op".into()));
        }
        let span = op.span().max(1);
        if id.clock > MAX_SAFE_INT || span - 1 > MAX_SAFE_INT - id.clock {
            return Err(CollabError::ClockOverflow);
        }
        for i in 0..span {
            let sub = OpId {
                client: id.client,
                clock: id.clock + i,
            };
            if self.seen.contains(&sub) || self.is_id_occupied(sub) {
                return Err(CollabError::SyncProtocol("operation identity overlap".into()));
            }
        }
        if let Op::TTable { payload, .. } = op {
            if payload.is_empty() || payload.len() > 512 {
                return Err(CollabError::SyncProtocol(format!(
                    "table payload out of range ({} bytes)",
                    payload.len()
                )));
            }
        }
        if !self.ready(op) {
            return Err(CollabError::SyncProtocol("op dependencies missing".into()));
        }
        Ok(())
    }

    fn ready(&self, op: &Op) -> bool {
        match op {
            Op::BCreate { .. } => true,
            Op::BMove { block, .. }
            | Op::BSet { block, .. }
            | Op::BDel { block, .. }
            | Op::TTable { block, .. } => self.blocks.contains_key(block),
            Op::TIns { block, parent, .. } => self
                .blocks
                .get(block)
                .is_some_and(|b| b.chars.contains_key(parent)),
            Op::TDel {
                block, target, len, ..
            } => {
                let Some(b) = self.blocks.get(block) else {
                    return false;
                };
                if *len as usize > b.chars.len() {
                    return false;
                }
                for i in 0..*len {
                    let Some(clock) = target.clock.checked_add(i) else {
                        return false;
                    };
                    if !b.chars.contains_key(&OpId {
                        client: target.client,
                        clock,
                    }) {
                        return false;
                    }
                }
                true
            }
            Op::Mark {
                block, start, end, ..
            } => self.blocks.get(block).is_some_and(|b| {
                b.chars.contains_key(&start.char_id) && b.chars.contains_key(&end.char_id)
            }),
        }
    }

    fn integrate(&mut self, op: &Op) {
        let id = op.id();
        self.seen.insert(id);
        let span = op.span();
        if span > 0 {
            self.clock = self.clock.max(id.clock + span - 1);
        }
        match op {
            Op::BCreate {
                id,
                parent,
                pos,
                block_type,
            } => {
                if self.blocks.contains_key(id) {
                    return;
                }
                let mut b = Block::new(*id, *parent, pos.clone());
                b.props.insert(
                    "type".to_owned(),
                    Reg {
                        value: block_type.clone(),
                        ts: *id,
                    },
                );
                self.blocks.insert(*id, b);
            }
            Op::BMove {
                id,
                block,
                parent,
                pos,
            } => {
                if let Some(b) = self.blocks.get_mut(block) {
                    if cmp_id(*id, b.loc.ts).is_gt() {
                        b.loc = Reg {
                            value: (*parent, pos.clone()),
                            ts: *id,
                        };
                    }
                }
            }
            Op::BSet {
                id,
                block,
                key,
                value,
            } => {
                if let Some(b) = self.blocks.get_mut(block) {
                    let replace = match b.props.get(key) {
                        None => true,
                        Some(cur) => cmp_id(*id, cur.ts).is_gt(),
                    };
                    if replace {
                        b.props.insert(
                            key.clone(),
                            Reg {
                                value: value.clone(),
                                ts: *id,
                            },
                        );
                    }
                }
            }
            Op::BDel { block, .. } => {
                if let Some(b) = self.blocks.get_mut(block) {
                    b.deleted = true;
                }
            }
            Op::TIns {
                id,
                block,
                parent,
                side,
                text,
            } => {
                let Some(b) = self.blocks.get_mut(block) else {
                    return;
                };
                if b.chars.contains_key(id) {
                    return;
                }
                let Some(&mut_parent_idx) = b.chars.get(parent) else {
                    return;
                };
                let mut parent_idx = mut_parent_idx;
                let mut cur_side = *side;
                let run_start = b.nodes.len();
                for (i, ch) in text.chars().enumerate() {
                    let char_id = OpId {
                        client: id.client,
                        clock: id.clock + i as u64,
                    };
                    let new_idx = b.nodes.len();
                    b.nodes.push(CharNode {
                        id: char_id,
                        ch,
                        deleted: false,
                        parent: Some(parent_idx),
                        side: cur_side,
                        left: Vec::new(),
                        right: Vec::new(),
                    });
                    b.insert_sorted(parent_idx, cur_side, new_idx);
                    b.chars.insert(char_id, new_idx);
                    parent_idx = new_idx;
                    cur_side = 1;
                }
                if b.nodes.len() > run_start {
                    b.patch_order(run_start..b.nodes.len());
                }
            }
            Op::TDel {
                block, target, len, ..
            } => {
                let Some(b) = self.blocks.get_mut(block) else {
                    return;
                };
                for i in 0..*len {
                    let cid = OpId {
                        client: target.client,
                        clock: target.clock + i,
                    };
                    if let Some(&idx) = b.chars.get(&cid) {
                        // `order` includes tombstones, so it stays valid.
                        b.nodes[idx].deleted = true;
                    }
                }
            }
            Op::Mark {
                id,
                block,
                key,
                value,
                start,
                end,
            } => {
                let Some(b) = self.blocks.get_mut(block) else {
                    return;
                };
                if b.marks.iter().any(|m| m.id == *id) {
                    return;
                }
                b.marks.push(MarkRec {
                    id: *id,
                    key: key.clone(),
                    value: value.clone(),
                    start: *start,
                    end: *end,
                });
            }
            Op::TTable { block, payload, .. } => {
                // The state blob does not record op IDs, so a resend after a reload
                // is only recognizable by content (payloads embed their own IDs).
                let list = self.tables.entry(*block).or_default();
                if !list.contains(payload) {
                    list.push(payload.clone());
                }
            }
        }
    }

    fn next(&mut self, client: u64, span: u64) -> Result<OpId, CollabError> {
        if client == 0 || client > MAX_SAFE_INT {
            return Err(CollabError::InvalidClientId(client));
        }
        if span == 0 || span > MAX_SAFE_INT - self.clock {
            return Err(CollabError::ClockOverflow);
        }
        let id = OpId {
            client,
            clock: self.clock + 1,
        };
        self.clock += span;
        Ok(id)
    }

    fn commit(&mut self, op: Op) -> Result<Op, CollabError> {
        self.apply(op.clone())?;
        Ok(op)
    }

    fn live_block(&self, id: OpId) -> Result<&Block, CollabError> {
        match self.blocks.get(&id) {
            Some(b) if !b.deleted => Ok(b),
            _ => Err(CollabError::UnknownBlock(id_key(id))),
        }
    }

    fn live_block_mut(&mut self, id: OpId) -> Result<&mut Block, CollabError> {
        match self.blocks.get_mut(&id) {
            Some(b) if !b.deleted => Ok(b),
            _ => Err(CollabError::UnknownBlock(id_key(id))),
        }
    }

    /// Reserves `count` document-unique operation IDs (for sub-CRDTs such as tables).
    pub fn allocate_op_ids(&mut self, count: u64) -> Result<Vec<OpId>, CollabError> {
        let first = self.next(self.client, count)?;
        Ok((0..count)
            .map(|i| OpId {
                client: first.client,
                clock: first.clock + i,
            })
            .collect())
    }

    /// Returns `true` if the block exists and is not deleted.
    pub fn has_block(&self, id: OpId) -> bool {
        self.blocks.get(&id).is_some_and(|b| !b.deleted)
    }

    /// Returns the retained `type` of a deleted block, or `None` if missing or live.
    pub fn deleted_block_type(&self, id: OpId) -> Option<String> {
        self.blocks.get(&id).and_then(|b| {
            if b.deleted {
                Some(
                    b.props
                        .get("type")
                        .map(|r| r.value.clone())
                        .unwrap_or_default(),
                )
            } else {
                None
            }
        })
    }

    /// Visible text of a live block.
    pub fn text(&mut self, block: OpId) -> Result<String, CollabError> {
        let b = self.live_block_mut(block)?;
        let vis = b.visible_indices();
        Ok(vis.into_iter().map(|idx| b.nodes[idx].ch).collect())
    }

    /// Visible children of `parent` in deterministic document order (with cycle-breaking to `ROOT`).
    pub fn children_of(&self, parent: OpId) -> Vec<OpId> {
        let kids = self.build_children_map();
        kids.get(&parent)
            .map(|arr| arr.iter().map(|b| b.id).collect())
            .unwrap_or_default()
    }

    /// Mints a position for a block inserted at `index` among `parent`'s visible
    /// children. `index` counts what [`Doc::children_of`] returns.
    fn pos_at(&self, parent: OpId, index: usize) -> Result<String, CollabError> {
        let owned = |b: &Block| b.id.client == self.client;
        if index == usize::MAX {
            let last = self
                .blocks
                .values()
                .filter(|b| b.id != ROOT && !b.deleted && b.loc.value.0 == parent)
                .max_by(|x, y| Self::cmp_siblings(x, y));
            return match last {
                Some(b) => mint_key(&b.loc.value.1, "", self.client, owned(b)),
                None => mint_key("", "", self.client, false),
            };
        }
        let map = self.build_children_map();
        let kids = map.get(&parent).map(Vec::as_slice).unwrap_or_default();
        let i = index.min(kids.len());
        let lo = i.checked_sub(1).map(|p| kids[p]);
        let lo_pos = lo.map_or("", |b| b.loc.value.1.as_str());
        // Siblings can share a position in older documents. Nothing sorts between
        // two equal keys, so land right after the whole tie.
        let hi_pos = kids[i..]
            .iter()
            .map(|b| b.loc.value.1.as_str())
            .find(|&p| p > lo_pos)
            .unwrap_or("");
        mint_key(lo_pos, hi_pos, self.client, lo.is_some_and(owned))
    }

    /// Document order of siblings: position first, block ID as the tie breaker.
    fn cmp_siblings(x: &Block, y: &Block) -> std::cmp::Ordering {
        x.loc
            .value
            .1
            .cmp(&y.loc.value.1)
            .then_with(|| cmp_id(x.id, y.id))
    }

    /// Creates a new block under `parent` at `index` (use `usize::MAX` to append).
    pub fn create_block(
        &mut self,
        block_type: &str,
        parent: OpId,
        index: usize,
    ) -> Result<Op, CollabError> {
        let pos = self.pos_at(parent, index)?;
        let id = self.next(self.client, 1)?;
        self.commit(Op::BCreate {
            id,
            parent,
            pos,
            block_type: block_type.to_owned(),
        })
    }

    /// Moves `block` under `parent` at `index` (use `usize::MAX` to append).
    pub fn move_block(
        &mut self,
        block: OpId,
        parent: OpId,
        index: usize,
    ) -> Result<Op, CollabError> {
        self.live_block(block)?;
        let pos = self.pos_at(parent, index)?;
        let id = self.next(self.client, 1)?;
        self.commit(Op::BMove {
            id,
            block,
            parent,
            pos,
        })
    }

    /// Position between sibling `after` and the first of `before` that sorts behind it.
    fn pos_between(&self, after: Option<OpId>, before: &[OpId]) -> Result<String, CollabError> {
        let lo = after.map(|id| self.live_block(id)).transpose()?;
        let lo_pos = lo.map_or("", |b| b.loc.value.1.as_str());
        let hi_pos = before
            .iter()
            .filter_map(|id| self.blocks.get(id))
            .map(|b| b.loc.value.1.as_str())
            .find(|&p| p > lo_pos)
            .unwrap_or("");
        let own_run = lo.is_some_and(|b| b.id.client == self.client);
        mint_key(lo_pos, hi_pos, self.client, own_run)
    }

    /// Like [`Doc::create_block`] for callers that already know the siblings around
    /// the target slot, which avoids rebuilding the sibling order for every block.
    /// `before` lists the siblings that follow the slot, nearest first.
    pub fn create_block_between(
        &mut self,
        block_type: &str,
        parent: OpId,
        after: Option<OpId>,
        before: &[OpId],
    ) -> Result<Op, CollabError> {
        let pos = self.pos_between(after, before)?;
        let id = self.next(self.client, 1)?;
        self.commit(Op::BCreate {
            id,
            parent,
            pos,
            block_type: block_type.to_owned(),
        })
    }

    /// Counterpart of [`Doc::create_block_between`] for an existing block.
    pub fn move_block_between(
        &mut self,
        block: OpId,
        parent: OpId,
        after: Option<OpId>,
        before: &[OpId],
    ) -> Result<Op, CollabError> {
        self.live_block(block)?;
        let pos = self.pos_between(after, before)?;
        let id = self.next(self.client, 1)?;
        self.commit(Op::BMove {
            id,
            block,
            parent,
            pos,
        })
    }

    /// Sets property `key` on `block` to `value`.
    pub fn set_prop(&mut self, block: OpId, key: &str, value: &str) -> Result<Op, CollabError> {
        self.live_block(block)?;
        let id = self.next(self.client, 1)?;
        self.commit(Op::BSet {
            id,
            block,
            key: key.to_owned(),
            value: value.to_owned(),
        })
    }

    /// Tombstones `block`.
    pub fn delete_block(&mut self, block: OpId) -> Result<Op, CollabError> {
        self.live_block(block)?;
        let id = self.next(self.client, 1)?;
        self.commit(Op::BDel { id, block })
    }

    /// Inserts `text` at visible codepoint `index` inside `block`.
    pub fn insert_text(
        &mut self,
        block: OpId,
        index: usize,
        text: &str,
    ) -> Result<Option<Op>, CollabError> {
        let n = text.chars().count();
        if n == 0 {
            return Ok(None);
        }
        let (parent, side) = {
            let b = self.live_block_mut(block)?;
            b.full_order();
            let ord = b.order.as_deref().unwrap_or_default();
            // Position behind the visible character in front of the insertion.
            let mut li_next = 0;
            let mut left = index;
            while left > 0 {
                let Some(&idx) = ord.get(li_next) else {
                    return Err(CollabError::IndexOutOfRange);
                };
                left -= usize::from(!b.nodes[idx].deleted);
                li_next += 1;
            }
            let l_idx = if li_next > 0 { ord[li_next - 1] } else { 0 };
            if b.nodes[l_idx].right.is_empty() {
                (b.nodes[l_idx].id, 1u8)
            } else {
                let r_idx = ord[li_next];
                (b.nodes[r_idx].id, 0u8)
            }
        };
        let id = self.next(self.client, n as u64)?;
        let op = self.commit(Op::TIns {
            id,
            block,
            parent,
            side,
            text: text.to_owned(),
        })?;
        Ok(Some(op))
    }

    /// Deletes `len` visible codepoints starting at `index`; may emit multiple ops (one per ID run).
    pub fn delete_text(
        &mut self,
        block: OpId,
        index: usize,
        len: usize,
    ) -> Result<Vec<Op>, CollabError> {
        let run_specs: Vec<(OpId, u64)> = {
            let b = self.live_block_mut(block)?;
            let vis = b.visible_indices();
            let start_i = index.min(vis.len());
            let end_i = index.saturating_add(len).min(vis.len());
            let slice = &vis[start_i..end_i];
            let mut specs = Vec::new();
            let mut i = 0;
            while i < slice.len() {
                let start = b.nodes[slice[i]].id;
                let mut run = 1usize;
                while i + run < slice.len() {
                    let next_id = b.nodes[slice[i + run]].id;
                    if next_id.client == start.client && next_id.clock == start.clock + run as u64 {
                        run += 1;
                    } else {
                        break;
                    }
                }
                specs.push((start, run as u64));
                i += run;
            }
            specs
        };
        let mut ops = Vec::with_capacity(run_specs.len());
        for (target, run) in run_specs {
            let id = self.next(self.client, 1)?;
            ops.push(Op::TDel {
                id,
                block,
                target,
                len: run,
            });
        }
        for op in &ops {
            self.apply(op.clone())?;
        }
        Ok(ops)
    }

    /// Formats visible codepoints `[from, to)`. `value == None` removes the mark.
    pub fn format(
        &mut self,
        block: OpId,
        from: usize,
        to: usize,
        key: &str,
        value: Option<&str>,
        expand: Option<bool>,
    ) -> Result<Option<Op>, CollabError> {
        let expand = expand.unwrap_or_else(|| is_expanding_mark(key));
        let (start, end) = {
            let b = self.live_block_mut(block)?;
            let vis = b.visible_indices();
            if from >= to || to > vis.len() {
                return Ok(None);
            }
            let start = Anchor {
                char_id: b.nodes[vis[from]].id,
                side: 0,
            };
            let end = if !expand {
                Anchor {
                    char_id: b.nodes[vis[to - 1]].id,
                    side: 1,
                }
            } else if to < vis.len() {
                Anchor {
                    char_id: b.nodes[vis[to]].id,
                    side: 0,
                }
            } else {
                END_ANCHOR
            };
            (start, end)
        };
        let id = self.next(self.client, 1)?;
        let op = self.commit(Op::Mark {
            id,
            block,
            key: key.to_owned(),
            value: value.map(str::to_owned),
            start,
            end,
        })?;
        Ok(Some(op))
    }

    /// Computes materialized Peritext spans for `block`.
    pub fn compute_spans(&mut self, block: OpId) -> Result<Vec<Span>, CollabError> {
        let b = self.live_block_mut(block)?;
        Ok(b.compute_spans())
    }

    /// IDs of visible characters in `block`, in document order.
    pub fn visible_ids(&mut self, block: OpId) -> Result<Vec<OpId>, CollabError> {
        let b = self.live_block_mut(block)?;
        let vis = b.visible_indices();
        Ok(vis.into_iter().map(|idx| b.nodes[idx].id).collect())
    }

    /// Visible index in front of each character of `chars`, tombstones included.
    /// `None` when any of them is not part of the block anymore.
    pub fn visible_offsets(
        &mut self,
        block: OpId,
        chars: &[OpId],
    ) -> Result<Option<Vec<usize>>, CollabError> {
        let b = self.live_block_mut(block)?;
        let order = b.full_order_owned();
        let mut offsets = HashMap::with_capacity(order.len());
        let mut visible = 0usize;
        for idx in order {
            let node = &b.nodes[idx];
            offsets.insert(node.id, visible);
            visible += usize::from(!node.deleted);
        }
        Ok(chars.iter().map(|c| offsets.get(c).copied()).collect())
    }

    /// Per-character text and active marks for `block`.
    pub fn rich_chars(&mut self, block: OpId) -> Result<Vec<RichChar>, CollabError> {
        let spans = self.compute_spans(block)?;
        let mut out = Vec::new();
        for sp in spans {
            for ch in sp.text.chars() {
                out.push(RichChar {
                    ch,
                    marks: sp.marks.clone(),
                });
            }
        }
        Ok(out)
    }

    /// Returns type, non-type props, and parent of a live block.
    pub fn block_info(&self, block: OpId) -> Result<BlockInfo, CollabError> {
        let b = self.live_block(block)?;
        let mut props = BTreeMap::new();
        for (k, v) in &b.props {
            if k != "type" {
                props.insert(k.clone(), v.value.clone());
            }
        }
        let block_type = b
            .props
            .get("type")
            .map(|r| r.value.clone())
            .unwrap_or_default();
        Ok(BlockInfo {
            block_type,
            props,
            parent: b.loc.value.0,
        })
    }

    /// Returns current location and winning LWW operation ID for `block`.
    pub fn block_location(&self, block: OpId) -> Result<BlockLocation, CollabError> {
        let b = self.live_block(block)?;
        Ok(BlockLocation {
            parent: b.loc.value.0,
            pos: b.loc.value.1.clone(),
            version: b.loc.ts,
        })
    }

    /// Winning write `OpId` for property `key` on `block`.
    pub fn prop_version(&self, block: OpId, key: &str) -> Result<Option<OpId>, CollabError> {
        let b = self.live_block(block)?;
        Ok(b.props.get(key).map(|r| r.ts))
    }

    /// Visible block IDs in document pre-order.
    pub fn block_ids(&self) -> Vec<OpId> {
        let kids = self.build_children_map();
        let mut out = Vec::new();
        fn walk(parent: OpId, kids: &HashMap<OpId, Vec<&Block>>, out: &mut Vec<OpId>) {
            if let Some(arr) = kids.get(&parent) {
                for b in arr {
                    out.push(b.id);
                    walk(b.id, kids, out);
                }
            }
        }
        walk(ROOT, &kids, &mut out);
        out
    }

    /// Stable anchor for a caret at visible codepoint `index`.
    pub fn anchor_at(&mut self, block: OpId, index: usize) -> Result<Anchor, CollabError> {
        let b = self.live_block_mut(block)?;
        let vis = b.visible_indices();
        if index == 0 || vis.is_empty() {
            return Ok(Anchor {
                char_id: ROOT,
                side: 1,
            });
        }
        let target_idx = vis[index.min(vis.len()) - 1];
        Ok(Anchor {
            char_id: b.nodes[target_idx].id,
            side: 1,
        })
    }

    /// Visible codepoint index of `anchor`; unknown anchors resolve to the end.
    pub fn resolve_anchor(&mut self, block: OpId, anchor: Anchor) -> usize {
        let Some(b) = self.blocks.get_mut(&block) else {
            return 0;
        };
        if anchor.char_id == ROOT {
            return 0;
        }
        let target_idx = b.chars.get(&anchor.char_id).copied();
        let ord = b.full_order_owned();
        let Some(t_idx) = target_idx else {
            return ord.iter().filter(|&&idx| !b.nodes[idx].deleted).count();
        };
        let mut n = 0usize;
        for &idx in &ord {
            if idx == t_idx {
                break;
            }
            if !b.nodes[idx].deleted {
                n += 1;
            }
        }
        let after = if !b.nodes[t_idx].deleted && anchor.side == 1 {
            1
        } else {
            0
        };
        n + after
    }

    /* ------------------------------------------------------------ binary state v1/v2 */

    /// Encodes the full replica state (`STATE_TAG = 0x53`, v1 or v2 if tables present).
    pub fn encode_state(&mut self) -> Result<Vec<u8>, CollabError> {
        let mut w = Writer::with_capacity(256);
        let state_version = if self.has_tables() {
            STATE_VERSION_V2
        } else {
            STATE_VERSION_V1
        };
        w.u8(MAGIC);
        w.u8(STATE_TAG);
        w.u8(state_version);
        w.uvar(self.clock)?;

        let mut block_ids: Vec<OpId> = self
            .blocks
            .keys()
            .copied()
            .filter(|&id| id != ROOT)
            .collect();
        block_ids.sort_by(|a, b| cmp_id(*a, *b));
        w.uvar(block_ids.len() as u64)?;

        for bid in block_ids {
            let b = self.blocks.get(&bid).unwrap();
            w.id(b.id)?;
            w.id(b.loc.value.0)?;
            w.str(&b.loc.value.1)?;
            w.id(b.loc.ts)?;
            w.u8(u8::from(b.deleted));
            w.uvar(b.props.len() as u64)?;
            for (k, r) in &b.props {
                w.str(k)?;
                w.str(&r.value)?;
                w.id(r.ts)?;
            }

            // Pre-order traversal: node, left subtrees, right subtrees.
            let mut list: Vec<usize> = Vec::with_capacity(b.chars.len().saturating_sub(1));
            let mut index_map: HashMap<usize, u64> = HashMap::with_capacity(b.chars.len());
            index_map.insert(0, 0);
            let mut stack: Vec<usize> = Vec::new();
            for &c in b.nodes[0].right.iter().rev() {
                stack.push(c);
            }
            for &c in b.nodes[0].left.iter().rev() {
                stack.push(c);
            }
            while let Some(n_idx) = stack.pop() {
                list.push(n_idx);
                index_map.insert(n_idx, list.len() as u64);
                let node = &b.nodes[n_idx];
                for &c in node.right.iter().rev() {
                    stack.push(c);
                }
                for &c in node.left.iter().rev() {
                    stack.push(c);
                }
            }
            w.uvar(list.len() as u64)?;
            for n_idx in list {
                let n = &b.nodes[n_idx];
                w.id(n.id)?;
                w.u8(n.side);
                let p_idx = n
                    .parent
                    .and_then(|p| index_map.get(&p).copied())
                    .ok_or_else(|| CollabError::CorruptState("missing char parent".into()))?;
                w.uvar(p_idx)?;
                w.u8(u8::from(n.deleted));
                let mut ch_buf = [0u8; 4];
                let ch_str = n.ch.encode_utf8(&mut ch_buf);
                w.str(ch_str)?;
            }

            let mut marks = b.marks.clone();
            marks.sort_by(|a, b| cmp_id(a.id, b.id));
            w.uvar(marks.len() as u64)?;
            for m in marks {
                w.id(m.id)?;
                w.str(&m.key)?;
                match m.value {
                    None => w.u8(0),
                    Some(ref v) => {
                        w.u8(1);
                        w.str(v)?;
                    }
                }
                w.id(m.start.char_id)?;
                w.u8(m.start.side);
                w.id(m.end.char_id)?;
                w.u8(m.end.side);
            }
        }

        if state_version == STATE_VERSION_V2 {
            let entries: Vec<(OpId, &[Vec<u8>])> = self
                .tables
                .iter()
                .filter(|(_, list)| !list.is_empty())
                .map(|(id, list)| (*id, list.as_slice()))
                .collect();
            w.uvar(entries.len() as u64)?;
            for (id, list) in entries {
                w.id(id)?;
                w.uvar(list.len() as u64)?;
                for payload in list {
                    w.blob(payload)?;
                }
            }
        }

        Ok(w.into_bytes())
    }

    /// Rebuilds a replica with `client` from `encode_state` output.
    pub fn from_state(client: u64, bytes: &[u8]) -> Result<Doc, CollabError> {
        let mut d = Doc::new(client)?;
        d.load_state(bytes)?;
        Ok(d)
    }

    /// Decodes a state blob into a headless (`client = 0`) replica.
    pub fn decode_state(bytes: &[u8]) -> Result<Doc, CollabError> {
        let mut d = Doc::new_server();
        d.load_state(bytes)?;
        Ok(d)
    }

    fn load_state(&mut self, bytes: &[u8]) -> Result<(), CollabError> {
        let mut r = Reader::new(bytes);
        let magic = r.u8()?;
        let tag = r.u8()?;
        if magic != MAGIC || tag != STATE_TAG {
            return Err(CollabError::CorruptState("not a state blob".into()));
        }
        let state_version = r.u8()?;
        if state_version != STATE_VERSION_V1 && state_version != STATE_VERSION_V2 {
            return Err(CollabError::UnsupportedVersion(state_version));
        }
        self.clock = r.uvar()?;
        let nb = r.uvar()? as usize;
        if nb > r.remaining() {
            return Err(CollabError::UnexpectedEof);
        }
        for _ in 0..nb {
            let id = r.id()?;
            let parent = r.id()?;
            let pos = r.str()?;
            let ts = r.id()?;
            let del_flag = r.u8()?;
            if del_flag > 1 {
                return Err(CollabError::BadFlag(del_flag));
            }
            let mut b = Block::new(id, parent, pos);
            b.loc.ts = ts;
            b.deleted = del_flag == 1;

            let np = r.uvar()? as usize;
            if np > r.remaining() {
                return Err(CollabError::UnexpectedEof);
            }
            for _ in 0..np {
                let key = r.str()?;
                let value = r.str()?;
                let p_ts = r.id()?;
                b.props.insert(key, Reg { value, ts: p_ts });
            }

            let nc = r.uvar()? as usize;
            if nc > r.remaining() {
                return Err(CollabError::UnexpectedEof);
            }
            let mut list: Vec<usize> = Vec::with_capacity(nc + 1);
            list.push(0);
            for _ in 0..nc {
                let cid = r.id()?;
                let side = r.side()?;
                let pi = r.uvar()? as usize;
                let c_del = r.u8()?;
                if c_del > 1 {
                    return Err(CollabError::BadFlag(c_del));
                }
                let ch_str = r.str()?;
                let mut chars_iter = ch_str.chars();
                let Some(ch) = chars_iter.next() else {
                    return Err(CollabError::CorruptState("empty char in state".into()));
                };
                if chars_iter.next().is_some()
                    || pi >= list.len()
                    || b.chars.contains_key(&cid)
                {
                    return Err(CollabError::CorruptState("corrupt state char".into()));
                }
                let parent_idx = list[pi];
                let new_idx = b.nodes.len();
                b.nodes.push(CharNode {
                    id: cid,
                    ch,
                    deleted: c_del == 1,
                    parent: Some(parent_idx),
                    side,
                    left: Vec::new(),
                    right: Vec::new(),
                });
                b.insert_sorted(parent_idx, side, new_idx);
                b.chars.insert(cid, new_idx);
                list.push(new_idx);
            }

            let nm = r.uvar()? as usize;
            if nm > r.remaining() {
                return Err(CollabError::UnexpectedEof);
            }
            for _ in 0..nm {
                let mid = r.id()?;
                let key = r.str()?;
                let has = r.u8()?;
                if has > 1 {
                    return Err(CollabError::BadFlag(has));
                }
                let value = if has == 1 { Some(r.str()?) } else { None };
                let start = r.anchor()?;
                let end = r.anchor()?;
                if !b.chars.contains_key(&start.char_id) || !b.chars.contains_key(&end.char_id) {
                    return Err(CollabError::CorruptState("mark anchor missing".into()));
                }
                b.marks.push(MarkRec {
                    id: mid,
                    key,
                    value,
                    start,
                    end,
                });
            }
            if self.blocks.contains_key(&id) {
                return Err(CollabError::CorruptState(format!(
                    "duplicate block {}",
                    id_key(id)
                )));
            }
            self.blocks.insert(id, b);
        }

        if state_version == STATE_VERSION_V2 {
            let nt = r.uvar()? as usize;
            if nt > r.remaining() {
                return Err(CollabError::UnexpectedEof);
            }
            for _ in 0..nt {
                let id = r.id()?;
                if !self.blocks.contains_key(&id) {
                    return Err(CollabError::CorruptState(format!(
                        "table payloads for unknown block {}",
                        id_key(id)
                    )));
                }
                let np = r.uvar()? as usize;
                if np > r.remaining() {
                    return Err(CollabError::UnexpectedEof);
                }
                let mut list = Vec::with_capacity(np);
                for _ in 0..np {
                    list.push(r.blob()?);
                }
                self.tables.insert(id, list);
            }
        }

        if !r.done() {
            return Err(CollabError::TrailingBytes);
        }
        Ok(())
    }

    /* ------------------------------------------------------------ materialized view */

    fn build_children_map(&self) -> HashMap<OpId, Vec<&Block>> {
        let mut eff: HashMap<OpId, Option<OpId>> = HashMap::new();
        let mut kids: HashMap<OpId, Vec<&Block>> = HashMap::new();
        for (&id, b) in &self.blocks {
            if id == ROOT || b.deleted {
                continue;
            }
            let parent = if let Some(&cached) = eff.get(&id) {
                cached
            } else {
                let mut visited = HashSet::new();
                visited.insert(id);
                let mut cur = b.loc.value.0;
                let mut result = Some(b.loc.value.0);
                while cur != ROOT {
                    if visited.contains(&cur) {
                        result = Some(ROOT);
                        break;
                    }
                    visited.insert(cur);
                    match self.blocks.get(&cur) {
                        Some(pb) if !pb.deleted => {
                            cur = pb.loc.value.0;
                        }
                        _ => {
                            result = None;
                            break;
                        }
                    }
                }
                eff.insert(id, result);
                result
            };
            if let Some(p) = parent {
                kids.entry(p).or_default().push(b);
            }
        }
        for arr in kids.values_mut() {
            arr.sort_by(|x, y| Self::cmp_siblings(x, y));
        }
        kids
    }

    /// Deterministic materialized view; identical across replicas once converged.
    pub fn view(&mut self) -> DocView {
        // Compute ordered (id, effective_parent) traversal first to avoid borrow conflicts.
        let ordered_pairs: Vec<(OpId, OpId)> = {
            let kids = self.build_children_map();
            let mut pairs = Vec::new();
            fn walk(parent: OpId, kids: &HashMap<OpId, Vec<&Block>>, out: &mut Vec<(OpId, OpId)>) {
                if let Some(arr) = kids.get(&parent) {
                    for b in arr {
                        out.push((b.id, parent));
                        walk(b.id, kids, out);
                    }
                }
            }
            walk(ROOT, &kids, &mut pairs);
            pairs
        };
        let mut blocks = Vec::with_capacity(ordered_pairs.len());
        for (bid, eff_parent) in ordered_pairs {
            let b = self.blocks.get_mut(&bid).unwrap();
            blocks.push(b.view(id_key(eff_parent)));
        }
        DocView { blocks }
    }

    /* ------------------------------------------------------------ compaction & GC */

    /// Strips non-`type` props and marks on deleted blocks while retaining all char tombstones.
    pub fn compact(&mut self) -> usize {
        for (&id, b) in &mut self.blocks {
            if id == ROOT || !b.deleted {
                continue;
            }
            let type_reg = b.props.remove("type");
            b.props.clear();
            if let Some(r) = type_reg {
                b.props.insert("type".to_owned(), r);
            }
            b.marks.clear();
        }
        0
    }

    /// Reports live character and tombstone counts across all non-root blocks.
    pub fn tombstone_stats(&self) -> TombstoneStats {
        let mut live_chars = 0usize;
        let mut tombstones = 0usize;
        for (&id, b) in &self.blocks {
            if id == ROOT {
                continue;
            }
            for (&cid, &idx) in &b.chars {
                if cid == ROOT {
                    continue;
                }
                if b.nodes[idx].deleted {
                    tombstones += 1;
                } else {
                    live_chars += 1;
                }
            }
        }
        TombstoneStats {
            live_chars,
            tombstones,
        }
    }

    /// Safely prunes leaf character tombstones with `id.clock <= barrier_clock`.
    /// Preserves mark anchors, live descendants, and block tombstones.
    pub fn compact_at_barrier(&mut self, barrier_clock: u64) -> usize {
        if barrier_clock == 0 {
            return 0;
        }
        let mut removed = 0usize;
        for (&id, b) in &mut self.blocks {
            if id == ROOT {
                continue;
            }
            if b.deleted {
                let type_reg = b.props.remove("type");
                b.props.clear();
                if let Some(r) = type_reg {
                    b.props.insert("type".to_owned(), r);
                }
                b.marks.clear();
            }
            let mut anchored = HashSet::new();
            for m in &b.marks {
                anchored.insert(m.start.char_id);
                anchored.insert(m.end.char_id);
            }
            let mut block_removed = 0usize;
            loop {
                let mut changed = false;
                let candidates: Vec<(OpId, usize)> = b
                    .chars
                    .iter()
                    .filter_map(|(&cid, &idx)| {
                        let n = &b.nodes[idx];
                        if idx == 0
                            || !n.deleted
                            || cid.clock > barrier_clock
                            || !n.left.is_empty()
                            || !n.right.is_empty()
                            || anchored.contains(&cid)
                        {
                            None
                        } else {
                            Some((cid, idx))
                        }
                    })
                    .collect();
                for (cid, idx) in candidates {
                    let parent = b.nodes[idx].parent;
                    let side = b.nodes[idx].side;
                    if let Some(p_idx) = parent {
                        b.remove_child_link(p_idx, side, idx);
                    }
                    b.chars.remove(&cid);
                    removed += 1;
                    block_removed += 1;
                    changed = true;
                }
                if !changed {
                    break;
                }
            }
            if block_removed > 0 {
                b.order = None;
            }
        }
        removed
    }

    /* ------------------------------------------------------------ server helpers */

    /// Bounds materialization before a caller sanitizes it for a read-only projection.
    pub fn read_only_projection_view(&mut self) -> Result<DocView, CollabError> {
        read_only_projection_view(self)
    }

    /// Builds a sanitized, bounded read-only state snapshot preserving visible block and character IDs.
    pub fn read_only_projection(&mut self, view: &DocView) -> Result<Doc, CollabError> {
        read_only_projection(self, view)
    }

    /// Generates ordinary operations to transform `self` into `target` and applies them to `self`.
    pub fn restore_from_snapshot(
        &mut self,
        target: &mut Doc,
        client: u64,
    ) -> Result<Vec<Op>, CollabError> {
        restore_from_snapshot(self, target, client)
    }
}

/* ------------------------------------------------------------------ read-only projection */

const READ_ONLY_MAX_BLOCKS: usize = 10_000;
const READ_ONLY_MAX_CHARS: usize = 200_000;
const READ_ONLY_MAX_MARKS: usize = 100_000;
const READ_ONLY_MAX_SOURCE_CHARS: u64 = 400_000;
const READ_ONLY_MAX_VIEW_WORK: u64 = 20_000_000;
const READ_ONLY_MAX_DEPTH: usize = 512;
const READ_ONLY_MAX_STATE_BYTES: usize = 8 << 20;

/// Bounds materialization before a caller sanitizes a view for read-only projection.
pub fn read_only_projection_view(d: &mut Doc) -> Result<DocView, CollabError> {
    if d.pending_count() != 0 || d.has_tables() || d.blocks.len() > READ_ONLY_MAX_BLOCKS + 1 {
        return Err(CollabError::UnsafeProjection(
            "document ineligible for projection".into(),
        ));
    }
    let mut source_chars: u64 = 0;
    let mut source_marks: u64 = 0;
    let mut source_work: u64 = 0;
    for block in d.blocks.values() {
        if block.chars.is_empty()
            || block.id.client > MAX_SAFE_INT
            || block.id.clock > MAX_SAFE_INT
        {
            return Err(CollabError::UnsafeProjection(
                "block metadata out of bounds".into(),
            ));
        }
        let n_chars = (block.chars.len() - 1) as u64;
        let n_marks = block.marks.len() as u64;
        source_chars = source_chars.saturating_add(n_chars);
        source_marks = source_marks.saturating_add(n_marks);
        source_work = source_work.saturating_add(n_chars.saturating_mul(n_marks));
        if source_chars > READ_ONLY_MAX_SOURCE_CHARS
            || source_marks > READ_ONLY_MAX_MARKS as u64
            || source_work > READ_ONLY_MAX_VIEW_WORK
        {
            return Err(CollabError::UnsafeProjection(
                "projection work budget exceeded".into(),
            ));
        }
        for &id in block.chars.keys() {
            if id.client > MAX_SAFE_INT || id.clock > MAX_SAFE_INT {
                return Err(CollabError::UnsafeProjection(
                    "character id exceeds safe integer".into(),
                ));
            }
        }
    }
    Ok(d.view())
}

/// Constructs a fresh read-only snapshot from an already-authorized, sanitized `DocView`.
pub fn read_only_projection(d: &mut Doc, view: &DocView) -> Result<Doc, CollabError> {
    if view.blocks.len() > READ_ONLY_MAX_BLOCKS {
        return Err(CollabError::UnsafeProjection("too many blocks".into()));
    }
    let original = read_only_projection_view(d)?;
    if original.blocks.len() != view.blocks.len() {
        return Err(CollabError::UnsafeProjection(
            "block count mismatch".into(),
        ));
    }

    let mut used_clients = HashSet::new();
    used_clients.insert(0u64);
    let mut used_ids = HashSet::new();
    used_ids.insert(ROOT);
    for block in d.blocks.values() {
        used_clients.insert(block.id.client);
        for &cid in block.chars.keys() {
            used_clients.insert(cid.client);
        }
    }

    let mut mark_client = MAX_SAFE_INT;
    while used_clients.contains(&mark_client) {
        if mark_client == 1 {
            return Err(CollabError::UnsafeProjection(
                "no unused mark client id available".into(),
            ));
        }
        mark_client -= 1;
    }

    let mut out = Doc::new_server();
    let mut depths: HashMap<OpId, usize> = HashMap::new();
    depths.insert(ROOT, 0);
    let mut visible_chars = 0usize;
    let mut mark_clock: u64 = 0;
    let mut projected_work: u64 = 0;

    for (source_view, visible) in original.blocks.iter().zip(view.blocks.iter()) {
        if visible.id != source_view.id
            || visible.parent != source_view.parent
            || visible.block_type != source_view.block_type
        {
            return Err(CollabError::UnsafeProjection(
                "block identity or hierarchy altered".into(),
            ));
        }
        let id = parse_key(&visible.id)
            .filter(|&id| id != ROOT && id.client <= MAX_SAFE_INT && id.clock <= MAX_SAFE_INT)
            .ok_or_else(|| CollabError::UnsafeProjection("invalid block id".into()))?;
        if !used_ids.insert(id) {
            return Err(CollabError::UnsafeProjection("duplicate block id".into()));
        }
        let parent = parse_key(&visible.parent)
            .filter(|p| {
                p.client <= MAX_SAFE_INT && p.clock <= MAX_SAFE_INT && out.blocks.contains_key(p)
            })
            .ok_or_else(|| CollabError::UnsafeProjection("invalid parent id".into()))?;
        let depth = depths[&parent] + 1;
        if depth > READ_ONLY_MAX_DEPTH {
            return Err(CollabError::UnsafeProjection("block depth exceeded".into()));
        }
        depths.insert(id, depth);

        let (source_pos, mut nodes_data) = {
            let source = d
                .blocks
                .get_mut(&id)
                .ok_or_else(|| CollabError::UnsafeProjection("missing source block".into()))?;
            let pos = source.loc.value.1.clone();
            let vis_idx = source.visible_indices();
            let list: Vec<(OpId, char)> = vis_idx
                .into_iter()
                .map(|idx| (source.nodes[idx].id, source.nodes[idx].ch))
                .collect();
            (pos, list)
        };

        let original_text: String = nodes_data.iter().map(|&(_, ch)| ch).collect();
        let mut visible_text = String::new();
        for sp in &visible.spans {
            visible_text.push_str(&sp.text);
        }
        if visible_text != original_text {
            if !visible_text.is_empty() {
                return Err(CollabError::UnsafeProjection(
                    "partial text rewrite rejected".into(),
                ));
            }
            nodes_data.clear();
        }

        visible_chars += nodes_data.len();
        if visible_chars > READ_ONLY_MAX_CHARS {
            return Err(CollabError::UnsafeProjection(
                "visible char limit exceeded".into(),
            ));
        }

        let mut projected = Block::new(id, parent, source_pos);
        projected.props.insert(
            "type".to_owned(),
            Reg {
                value: visible.block_type.clone(),
                ts: id,
            },
        );
        for (key, value) in &visible.props {
            if key == "type" {
                return Err(CollabError::UnsafeProjection(
                    "props must not contain type".into(),
                ));
            }
            projected.props.insert(
                key.clone(),
                Reg {
                    value: value.clone(),
                    ts: id,
                },
            );
        }

        let mut clone_ids = Vec::with_capacity(nodes_data.len());
        for &(cid, ch) in &nodes_data {
            if cid == ROOT || !used_ids.insert(cid) {
                return Err(CollabError::UnsafeProjection(
                    "duplicate character id".into(),
                ));
            }
            let idx = projected.nodes.len();
            projected.nodes.push(CharNode {
                id: cid,
                ch,
                deleted: false,
                parent: None,
                side: 1,
                left: Vec::new(),
                right: Vec::new(),
            });
            projected.chars.insert(cid, idx);
            clone_ids.push((cid, idx));
        }

        // Balanced attachment preserves exact visible order with logarithmic ancestry.
        let mut attach_stack: Vec<(usize, usize, usize, Side)> = vec![(0, clone_ids.len(), 0, 1)];
        while let Some((lo, hi, parent_idx, side)) = attach_stack.pop() {
            if lo >= hi {
                continue;
            }
            let mid = lo + (hi - lo) / 2;
            let node_idx = clone_ids[mid].1;
            projected.nodes[node_idx].parent = Some(parent_idx);
            projected.nodes[node_idx].side = side;
            if side == 0 {
                projected.nodes[parent_idx].left.push(node_idx);
            } else {
                projected.nodes[parent_idx].right.push(node_idx);
            }
            // Push right first so left is popped first (matching recursion order).
            attach_stack.push((mid + 1, hi, node_idx, 1));
            attach_stack.push((lo, mid, node_idx, 0));
        }

        let mut at = 0usize;
        for sp in &visible.spans {
            let size = sp.text.chars().count();
            if size == 0 {
                continue;
            }
            if at + size > clone_ids.len() {
                return Err(CollabError::UnsafeProjection("span length mismatch".into()));
            }
            for (key, value) in &sp.marks {
                mark_clock += 1;
                if mark_clock > READ_ONLY_MAX_MARKS as u64 {
                    return Err(CollabError::UnsafeProjection("mark limit exceeded".into()));
                }
                projected.marks.push(MarkRec {
                    id: OpId {
                        client: mark_client,
                        clock: mark_clock,
                    },
                    key: key.clone(),
                    value: Some(value.clone()),
                    start: Anchor {
                        char_id: clone_ids[at].0,
                        side: 0,
                    },
                    end: Anchor {
                        char_id: clone_ids[at + size - 1].0,
                        side: 1,
                    },
                });
            }
            at += size;
        }
        if at != clone_ids.len() {
            return Err(CollabError::UnsafeProjection("span coverage mismatch".into()));
        }
        projected_work = projected_work
            .saturating_add((clone_ids.len() as u64).saturating_mul(projected.marks.len() as u64));
        if projected_work > READ_ONLY_MAX_VIEW_WORK {
            return Err(CollabError::UnsafeProjection(
                "projected work limit exceeded".into(),
            ));
        }
        out.blocks.insert(id, projected);
    }

    out.clock = d.clock.max(mark_clock);
    if out.clock > MAX_SAFE_INT {
        return Err(CollabError::UnsafeProjection(
            "clock exceeds safe integer".into(),
        ));
    }
    if !same_projection_view(&out.view(), view) {
        return Err(CollabError::UnsafeProjection(
            "output does not match sanitized view".into(),
        ));
    }
    if out.encode_state()?.len() > READ_ONLY_MAX_STATE_BYTES {
        return Err(CollabError::UnsafeProjection(
            "encoded state exceeds size limit".into(),
        ));
    }
    Ok(out)
}

fn same_projection_view(a: &DocView, b: &DocView) -> bool {
    if a.blocks.len() != b.blocks.len() {
        return false;
    }
    for (x, y) in a.blocks.iter().zip(b.blocks.iter()) {
        if x.id != y.id || x.parent != y.parent || x.block_type != y.block_type || x.props != y.props
        {
            return false;
        }
        if !same_projection_spans(&x.spans, &y.spans) {
            return false;
        }
    }
    true
}

fn same_projection_spans(a: &[Span], b: &[Span]) -> bool {
    let mut left_iter = a
        .iter()
        .flat_map(|s| s.text.chars().map(move |ch| (ch, &s.marks)));
    let mut right_iter = b
        .iter()
        .flat_map(|s| s.text.chars().map(move |ch| (ch, &s.marks)));
    loop {
        match (left_iter.next(), right_iter.next()) {
            (None, None) => return true,
            (Some((lc, lm)), Some((rc, rm))) if lc == rc && lm == rm => continue,
            _ => return false,
        }
    }
}

/* ------------------------------------------------------------------ snapshot restore */

/// Generates ordinary operations to transform `cur` into `target` and applies them to `cur`.
pub fn restore_from_snapshot(
    cur: &mut Doc,
    target: &mut Doc,
    client: u64,
) -> Result<Vec<Op>, CollabError> {
    if client == 0 || client > MAX_SAFE_INT {
        return Err(CollabError::InvalidClientId(client));
    }
    if cur.pending_count() != 0 || target.pending_count() != 0 {
        return Err(CollabError::RestoreUnrepresentable(
            "unresolved operations".into(),
        ));
    }
    if cur.has_tables() || target.has_tables() {
        return Err(CollabError::RestoreUnrepresentable(
            "experimental table content".into(),
        ));
    }
    check_restore_complexity(cur)?;
    check_restore_complexity(target)?;

    let cur_state = cur.encode_state()?;
    let mut working = Doc::from_state(client, &cur_state)?;
    let ops = restore_ops(&mut working, target, client)?;
    apply_restore_plan(cur, &working, &ops)?;
    Ok(ops)
}

fn check_restore_complexity(doc: &Doc) -> Result<(), CollabError> {
    const MAX_WORK: u64 = 5_000_000;
    let mut total: u64 = 0;
    for (&id, block) in &doc.blocks {
        if id == ROOT
            || block.deleted
            || block.marks.is_empty()
            || !visible_restore_block(doc, id)
        {
            continue;
        }
        let visible = block
            .chars
            .iter()
            .filter(|(&cid, &idx)| cid != ROOT && !block.nodes[idx].deleted)
            .count() as u64;
        let marks = block.marks.len() as u64;
        if visible > MAX_WORK / marks || total > MAX_WORK - visible * marks {
            return Err(CollabError::RestoreUnrepresentable(
                "too many mark boundaries".into(),
            ));
        }
        total += visible * marks;
    }
    Ok(())
}

fn visible_restore_block(doc: &Doc, mut id: OpId) -> bool {
    let mut visited = HashSet::new();
    while id != ROOT {
        if !visited.insert(id) {
            return true;
        }
        let Some(block) = doc.blocks.get(&id) else {
            return false;
        };
        if block.deleted {
            return false;
        }
        id = block.loc.value.0;
    }
    true
}

fn apply_restore_plan(cur: &mut Doc, working: &Doc, ops: &[Op]) -> Result<(), CollabError> {
    if working.pending_count() != 0 {
        return Err(CollabError::RestoreUnrepresentable(
            "generated operations have missing dependencies".into(),
        ));
    }
    for op in ops {
        if cur.seen.contains(&op.id()) || cur.is_structural_dup(op) {
            return Err(CollabError::RestoreUnrepresentable(
                "generated operation ID conflicts with current history".into(),
            ));
        }
    }
    for op in ops {
        cur.apply(op.clone())?;
    }
    Ok(())
}

fn restore_ops(cur: &mut Doc, target: &mut Doc, client: u64) -> Result<Vec<Op>, CollabError> {
    let mut ops = Vec::new();
    let tv = target.view();
    let cv = cur.view();
    let mut cur_blocks: HashMap<&str, &BlockView> = HashMap::with_capacity(cv.blocks.len());
    for b in &cv.blocks {
        cur_blocks.insert(b.id.as_str(), b);
    }
    let positions = restore_positions(target, &tv);
    let mut mapped: HashMap<OpId, OpId> = HashMap::new();
    mapped.insert(ROOT, ROOT);
    let mut retained: HashSet<OpId> = HashSet::new();

    for tb in &tv.blocks {
        let Some(target_id) = parse_key(&tb.id) else {
            continue;
        };
        let Some(target_parent) = parse_key(&tb.parent) else {
            continue;
        };
        let Some(&parent) = mapped.get(&target_parent) else {
            continue;
        };
        let cb_opt = cur_blocks.get(tb.id.as_str()).copied();
        let bid = if let Some(cb) = cb_opt {
            retained.insert(target_id);
            let want_pos = positions.get(&target_id).cloned().unwrap_or_default();
            let (cur_parent, cur_pos) = {
                let b = &cur.blocks[&target_id];
                (b.loc.value.0, b.loc.value.1.clone())
            };
            if cur_parent != parent || cur_pos != want_pos {
                let op = Op::BMove {
                    id: cur.next(client, 1)?,
                    block: target_id,
                    parent,
                    pos: want_pos,
                };
                cur.apply(op.clone())?;
                ops.push(op);
            }
            if cb.block_type != tb.block_type {
                let op = Op::BSet {
                    id: cur.next(client, 1)?,
                    block: target_id,
                    key: "type".to_owned(),
                    value: tb.block_type.clone(),
                };
                cur.apply(op.clone())?;
                ops.push(op);
            }
            target_id
        } else {
            let want_pos = positions.get(&target_id).cloned().unwrap_or_default();
            let created = Op::BCreate {
                id: cur.next(client, 1)?,
                parent,
                pos: want_pos,
                block_type: tb.block_type.clone(),
            };
            let new_id = created.id();
            cur.apply(created.clone())?;
            ops.push(created);
            new_id
        };
        mapped.insert(target_id, bid);

        let clean_dest = cur
            .blocks
            .get(&bid)
            .is_some_and(|b| b.chars.len() == 1 && b.marks.is_empty());
        if cb_opt.is_none() || clean_dest {
            let source_block = target.blocks.get(&target_id).unwrap();
            clone_restore_text(cur, bid, source_block, client, &mut ops)?;
        } else {
            let mut want_text = String::new();
            for sp in &tb.spans {
                want_text.push_str(&sp.text);
            }
            let have = cur.text(bid)?;
            if have != want_text {
                let n = have.chars().count();
                if n > 0 {
                    let del_ops = cur.delete_text(bid, 0, n)?;
                    ops.extend(del_ops);
                }
                if !want_text.is_empty() {
                    if let Some(ins_op) = cur.insert_text(bid, 0, &want_text)? {
                        ops.push(ins_op);
                    }
                }
            }
            let source_block = target.blocks.get_mut(&target_id).unwrap();
            restore_existing_marks(cur, bid, source_block, client, &mut ops)?;
        }

        let mut keys: Vec<String> = tb.props.keys().cloned().collect();
        if let Some(cb) = cb_opt {
            for k in cb.props.keys() {
                if !tb.props.contains_key(k) {
                    keys.push(k.clone());
                }
            }
        }
        keys.sort();
        keys.dedup();
        for key in keys {
            let present = tb.props.contains_key(&key);
            let want = tb.props.get(&key).map(String::as_str).unwrap_or("");
            let had = cb_opt.is_some_and(|cb| cb.props.contains_key(&key));
            let have = cb_opt
                .and_then(|cb| cb.props.get(&key))
                .map(String::as_str)
                .unwrap_or("");
            if (cb_opt.is_none() && !present)
                || (cb_opt.is_some() && have == want && (had || !present))
            {
                continue;
            }
            let op = Op::BSet {
                id: cur.next(client, 1)?,
                block: bid,
                key,
                value: want.to_owned(),
            };
            cur.apply(op.clone())?;
            ops.push(op);
        }
    }

    for cb in &cv.blocks {
        let Some(bid) = parse_key(&cb.id) else {
            continue;
        };
        if retained.contains(&bid) {
            continue;
        }
        let op = Op::BDel {
            id: cur.next(client, 1)?,
            block: bid,
        };
        cur.apply(op.clone())?;
        ops.push(op);
    }
    Ok(ops)
}

fn clone_restore_text(
    doc: &mut Doc,
    bid: OpId,
    source: &Block,
    client: u64,
    ops: &mut Vec<Op>,
) -> Result<(), CollabError> {
    let mut mapped: HashMap<OpId, OpId> = HashMap::new();
    mapped.insert(ROOT, ROOT);
    let mut deleted: Vec<OpId> = Vec::new();

    // Iterative DFS preserving exact Go recursive cloneRestoreText order.
    let mut stack: Vec<(usize, OpId)> = Vec::new();
    for &c in source.nodes[0].right.iter().rev() {
        stack.push((c, ROOT));
    }
    for &c in source.nodes[0].left.iter().rev() {
        stack.push((c, ROOT));
    }
    while let Some((first_idx, parent_id)) = stack.pop() {
        let mut chain = vec![first_idx];
        while source.nodes[*chain.last().unwrap()].right.len() == 1 {
            let next = source.nodes[*chain.last().unwrap()].right[0];
            chain.push(next);
        }
        let text: String = chain.iter().map(|&idx| source.nodes[idx].ch).collect();
        let op = Op::TIns {
            id: doc.next(client, chain.len() as u64)?,
            block: bid,
            parent: parent_id,
            side: source.nodes[first_idx].side,
            text,
        };
        let base_id = op.id();
        doc.apply(op.clone())?;
        ops.push(op);
        for (i, &idx) in chain.iter().enumerate() {
            let new_id = OpId {
                client: base_id.client,
                clock: base_id.clock + i as u64,
            };
            mapped.insert(source.nodes[idx].id, new_id);
            if source.nodes[idx].deleted {
                deleted.push(new_id);
            }
        }
        // Push children in reverse so they pop in exact order:
        // for i in 0..chain.len(): left children of chain[i]; then for last element: right children.
        if let Some(&last_idx) = chain.last() {
            let last_new_id = mapped[&source.nodes[last_idx].id];
            for &c in source.nodes[last_idx].right.iter().rev() {
                stack.push((c, last_new_id));
            }
        }
        for &idx in chain.iter().rev() {
            let new_id = mapped[&source.nodes[idx].id];
            for &c in source.nodes[idx].left.iter().rev() {
                stack.push((c, new_id));
            }
        }
    }

    let mut i = 0usize;
    while i < deleted.len() {
        let mut j = i + 1;
        while j < deleted.len()
            && deleted[j].client == deleted[i].client
            && deleted[j].clock == deleted[j - 1].clock + 1
        {
            j += 1;
        }
        let op = Op::TDel {
            id: doc.next(client, 1)?,
            block: bid,
            target: deleted[i],
            len: (j - i) as u64,
        };
        doc.apply(op.clone())?;
        ops.push(op);
        i = j;
    }

    let mut marks = source.marks.clone();
    marks.sort_by(|a, b| cmp_id(a.id, b.id));
    for m in marks {
        let start = mapped
            .get(&m.start.char_id)
            .copied()
            .ok_or_else(|| CollabError::RestoreUnrepresentable("missing source character".into()))?;
        let end = mapped
            .get(&m.end.char_id)
            .copied()
            .ok_or_else(|| CollabError::RestoreUnrepresentable("missing source character".into()))?;
        let op = Op::Mark {
            id: doc.next(client, 1)?,
            block: bid,
            key: m.key,
            value: m.value,
            start: Anchor {
                char_id: start,
                side: m.start.side,
            },
            end: Anchor {
                char_id: end,
                side: m.end.side,
            },
        };
        doc.apply(op.clone())?;
        ops.push(op);
    }
    Ok(())
}

fn restore_existing_marks(
    doc: &mut Doc,
    bid: OpId,
    source: &mut Block,
    client: u64,
    ops: &mut Vec<Op>,
) -> Result<(), CollabError> {
    {
        let dest = doc.blocks.get_mut(&bid).unwrap();
        if (source.marks.is_empty() && dest.marks.is_empty())
            || same_restore_mark_state(source, dest)
        {
            return Ok(());
        }
        for b in [&*source, &*dest] {
            for m in &b.marks {
                if (m.start.char_id == ROOT && m.start.side == 1)
                    || (m.end.char_id == ROOT && m.end.side == 1)
                {
                    return Err(CollabError::RestoreUnrepresentable(
                        "dynamic root mark anchor".into(),
                    ));
                }
            }
        }
    }

    let want_order = source.full_order_owned();
    let mapped = {
        let dest = doc.blocks.get_mut(&bid).unwrap();
        let vis = dest.visible_indices();
        let mut map = HashMap::new();
        map.insert(ROOT, ROOT);
        let mut index = 0usize;
        for idx in want_order {
            let snode = &source.nodes[idx];
            if snode.deleted {
                continue;
            }
            if index >= vis.len() || snode.ch != dest.nodes[vis[index]].ch {
                return Err(CollabError::RestoreUnrepresentable("text differs".into()));
            }
            map.insert(snode.id, dest.nodes[vis[index]].id);
            index += 1;
        }
        if index != vis.len() {
            return Err(CollabError::RestoreUnrepresentable("text differs".into()));
        }
        for m in &source.marks {
            if !map.contains_key(&m.start.char_id) {
                return Err(CollabError::RestoreUnrepresentable(
                    "deleted start anchor".into(),
                ));
            }
            if !map.contains_key(&m.end.char_id) {
                return Err(CollabError::RestoreUnrepresentable(
                    "deleted end anchor".into(),
                ));
            }
        }
        if canonical_restore_overlay(source, dest, &map) && equivalent_restore_marks(source, dest)?
        {
            return Ok(());
        }
        map
    };

    let (ordered_keys, first_char_id) = {
        let dest = doc.blocks.get_mut(&bid).unwrap();
        let mut keys: Vec<String> = dest.marks.iter().map(|m| m.key.clone()).collect();
        keys.sort();
        keys.dedup();
        let ord = dest.full_order_owned();
        if !keys.is_empty() && ord.is_empty() {
            return Err(CollabError::RestoreUnrepresentable(
                "empty block has mark history".into(),
            ));
        }
        let first_id = ord.first().map(|&idx| dest.nodes[idx].id).unwrap_or(ROOT);
        (keys, first_id)
    };

    for key in ordered_keys {
        let op = Op::Mark {
            id: doc.next(client, 1)?,
            block: bid,
            key,
            value: None,
            start: Anchor {
                char_id: first_char_id,
                side: 0,
            },
            end: Anchor {
                char_id: ROOT,
                side: 0,
            },
        };
        doc.apply(op.clone())?;
        ops.push(op);
    }

    let mut marks = source.marks.clone();
    marks.sort_by(|a, b| cmp_id(a.id, b.id));
    for m in marks {
        let op = Op::Mark {
            id: doc.next(client, 1)?,
            block: bid,
            key: m.key,
            value: m.value,
            start: Anchor {
                char_id: mapped[&m.start.char_id],
                side: m.start.side,
            },
            end: Anchor {
                char_id: mapped[&m.end.char_id],
                side: m.end.side,
            },
        };
        doc.apply(op.clone())?;
        ops.push(op);
    }

    let dest = doc.blocks.get_mut(&bid).unwrap();
    if !equivalent_restore_marks(source, dest)? {
        return Err(CollabError::RestoreUnrepresentable(
            "insertion behavior differs".into(),
        ));
    }
    Ok(())
}

fn canonical_restore_overlay(
    source: &Block,
    dest: &mut Block,
    mapped: &HashMap<OpId, OpId>,
) -> bool {
    let mut want = source.marks.clone();
    let mut have = dest.marks.clone();
    want.sort_by(|a, b| cmp_id(a.id, b.id));
    have.sort_by(|a, b| cmp_id(a.id, b.id));
    if have.len() < want.len() {
        return false;
    }
    let boundary = have.len() - want.len();
    for (src, dst) in want.iter().zip(have[boundary..].iter()) {
        let (Some(&start), Some(&end)) =
            (mapped.get(&src.start.char_id), mapped.get(&src.end.char_id))
        else {
            return false;
        };
        if src.key != dst.key
            || src.value != dst.value
            || dst.start
                != (Anchor {
                    char_id: start,
                    side: src.start.side,
                })
            || dst.end
                != (Anchor {
                    char_id: end,
                    side: src.end.side,
                })
        {
            return false;
        }
    }
    let ord = dest.full_order_owned();
    let mut index: HashMap<OpId, usize> = HashMap::with_capacity(ord.len());
    for (i, &idx) in ord.iter().enumerate() {
        index.insert(dest.nodes[idx].id, i);
    }
    let mut by_key: HashMap<&str, Vec<&MarkRec>> = HashMap::new();
    for m in &have[..boundary] {
        by_key.entry(m.key.as_str()).or_default().push(m);
    }
    for history in by_key.values() {
        let clear = *history.last().unwrap();
        if clear.value.is_some()
            || clear.start.char_id == ROOT
            || clear.start.side != 0
            || clear.end
                != (Anchor {
                    char_id: ROOT,
                    side: 0,
                })
        {
            return false;
        }
        let Some(&first) = index.get(&clear.start.char_id) else {
            return false;
        };
        for &m in &history[..history.len() - 1] {
            if m.start.char_id == ROOT {
                if m.start.side == 1 {
                    return false;
                }
                continue;
            }
            let Some(&pos) = index.get(&m.start.char_id) else {
                return false;
            };
            if pos < first {
                return false;
            }
        }
    }
    true
}

fn same_restore_mark_state(a: &mut Block, b: &mut Block) -> bool {
    let ao = a.full_order_owned();
    let bo = b.full_order_owned();
    if ao.len() != bo.len() || a.marks.len() != b.marks.len() {
        return false;
    }
    let mut mapped: HashMap<OpId, OpId> = HashMap::with_capacity(ao.len() + 1);
    mapped.insert(ROOT, ROOT);
    for (&ai, &bi) in ao.iter().zip(bo.iter()) {
        let x = &a.nodes[ai];
        let y = &b.nodes[bi];
        if x.ch != y.ch || x.deleted != y.deleted || x.side != y.side {
            return false;
        }
        mapped.insert(x.id, y.id);
    }
    for (&ai, &bi) in ao.iter().zip(bo.iter()) {
        let ap = a.nodes[ai]
            .parent
            .map(|p| a.nodes[p].id)
            .unwrap_or(ROOT);
        let bp = b.nodes[bi]
            .parent
            .map(|p| b.nodes[p].id)
            .unwrap_or(ROOT);
        if mapped.get(&ap).copied() != Some(bp) {
            return false;
        }
    }
    let mut am = a.marks.clone();
    let mut bm = b.marks.clone();
    am.sort_by(|x, y| cmp_id(x.id, y.id));
    bm.sort_by(|x, y| cmp_id(x.id, y.id));
    for (x, y) in am.iter().zip(bm.iter()) {
        let (Some(&start), Some(&end)) =
            (mapped.get(&x.start.char_id), mapped.get(&x.end.char_id))
        else {
            return false;
        };
        if x.key != y.key
            || x.value != y.value
            || y.start
                != (Anchor {
                    char_id: start,
                    side: x.start.side,
                })
            || y.end
                != (Anchor {
                    char_id: end,
                    side: x.end.side,
                })
        {
            return false;
        }
    }
    true
}

fn equivalent_restore_marks(a: &mut Block, b: &mut Block) -> Result<bool, CollabError> {
    if a.compute_spans() != b.compute_spans() {
        return Ok(false);
    }
    if a.marks.is_empty() && b.marks.is_empty() {
        return Ok(true);
    }
    let marks_sum = (a.marks.len() + b.marks.len()) as u64;
    let ea = RestoreMarkEvaluator::new(a)?;
    let eb = RestoreMarkEvaluator::new(b)?;
    if ea.visible.len() != eb.visible.len() {
        return Ok(false);
    }
    if ((ea.visible.len() + 1) as u64) * marks_sum > 5_000_000 {
        return Err(CollabError::RestoreUnrepresentable(
            "too many mark boundaries".into(),
        ));
    }
    for i in 0..=ea.visible.len() {
        if ea.at(i) != eb.at(i) {
            return Ok(false);
        }
    }
    Ok(true)
}

struct RestoreMarkEvaluator<'a> {
    block: &'a Block,
    order: Vec<usize>,
    visible: Vec<OpId>,
    index: HashMap<OpId, usize>,
}

impl<'a> RestoreMarkEvaluator<'a> {
    fn new(b: &'a mut Block) -> Result<Self, CollabError> {
        let order = b.full_order_owned();
        let mut visible = Vec::new();
        let mut index = HashMap::with_capacity(order.len());
        for (i, &idx) in order.iter().enumerate() {
            let n = &b.nodes[idx];
            index.insert(n.id, i);
            if !n.deleted {
                visible.push(n.id);
            }
        }
        for m in &b.marks {
            if m.start.char_id != ROOT && !index.contains_key(&m.start.char_id) {
                return Err(CollabError::RestoreUnrepresentable(
                    "missing start anchor".into(),
                ));
            }
            if m.end.char_id != ROOT && !index.contains_key(&m.end.char_id) {
                return Err(CollabError::RestoreUnrepresentable(
                    "missing end anchor".into(),
                ));
            }
        }
        Ok(Self {
            block: b,
            order,
            visible,
            index,
        })
    }

    fn at(&self, visible_offset: usize) -> BTreeMap<&str, &str> {
        let insert = if visible_offset > 0 {
            self.index[&self.visible[visible_offset - 1]] + 1
        } else if self.block.nodes[0].right.is_empty() {
            self.order.len()
        } else {
            0
        };
        let slot = |a: Anchor| -> u64 {
            if a.char_id == ROOT && a.side == 0 {
                return u64::MAX;
            }
            let mut i = 0u64;
            if a.char_id != ROOT {
                let raw = self.index[&a.char_id];
                i = if raw >= insert { raw + 1 } else { raw } as u64;
            }
            4 * i + if a.side == 1 { 2 } else { 0 }
        };
        let position = 4 * (insert as u64) + 1;
        let mut best: HashMap<&str, &MarkRec> = HashMap::new();
        for m in &self.block.marks {
            if slot(m.start) < position && position < slot(m.end) {
                let replace = match best.get(m.key.as_str()) {
                    None => true,
                    Some(prev) => cmp_id(m.id, prev.id).is_gt(),
                };
                if replace {
                    best.insert(m.key.as_str(), m);
                }
            }
        }
        let mut out = BTreeMap::new();
        for (key, m) in best {
            if let Some(ref v) = m.value {
                out.insert(key, v.as_str());
            }
        }
        out
    }
}

fn restore_positions(target: &Doc, view: &DocView) -> HashMap<OpId, String> {
    #[derive(Clone)]
    struct Entry {
        id: OpId,
        pos: String,
    }
    let mut groups: HashMap<&str, Vec<Entry>> = HashMap::new();
    let mut positions = HashMap::with_capacity(view.blocks.len());
    for block in &view.blocks {
        let Some(id) = parse_key(&block.id) else {
            continue;
        };
        let pos = target.blocks[&id].loc.value.1.clone();
        positions.insert(id, pos.clone());
        groups
            .entry(block.parent.as_str())
            .or_default()
            .push(Entry { id, pos });
    }
    for siblings in groups.values() {
        let mut tied = false;
        let mut valid = true;
        for (i, e) in siblings.iter().enumerate() {
            if !is_valid_key(&e.pos) {
                valid = false;
            }
            if i > 0 && siblings[i - 1].pos == e.pos {
                tied = true;
            }
        }
        if !tied {
            continue;
        }
        if valid {
            let mut start = 0usize;
            while start < siblings.len() {
                let mut end = start + 1;
                while end < siblings.len() && siblings[end].pos == siblings[start].pos {
                    end += 1;
                }
                if end - start > 1 {
                    let mut prefix = format!("{}0", siblings[start].pos);
                    if end < siblings.len() {
                        if let Some(suffix) = siblings[end].pos.strip_prefix(&siblings[start].pos) {
                            let zeroes = suffix.bytes().take_while(|&b| b == b'0').count();
                            prefix = format!(
                                "{}{}",
                                siblings[start].pos,
                                "0".repeat(zeroes + 1)
                            );
                        }
                    }
                    if prefix.len() > 1024 {
                        valid = false;
                        break;
                    }
                    for (offset, sib) in siblings[(start + 1)..end].iter().enumerate() {
                        positions.insert(
                            sib.id,
                            format!("{prefix}{}", restore_rank((offset + 1) as u64)),
                        );
                    }
                }
                start = end;
            }
        }
        if !valid {
            for (i, e) in siblings.iter().enumerate() {
                positions.insert(e.id, restore_rank((i + 1) as u64));
            }
        }
    }
    positions
}

fn restore_rank(mut n: u64) -> String {
    const DIGITS: &[u8; 62] = b"0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz";
    let mut out = [b'0'; 12];
    for i in (0..=10).rev() {
        out[i] = DIGITS[(n % 62) as usize];
        n /= 62;
    }
    out[11] = b'V';
    String::from_utf8(out.to_vec()).unwrap()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn text_editing_and_marks() {
        let mut d = Doc::new(1).unwrap();
        let p = d.create_block("paragraph", ROOT, usize::MAX).unwrap().id();
        d.insert_text(p, 0, "helo").unwrap();
        d.insert_text(p, 3, "l").unwrap();
        d.insert_text(p, 5, " 世界🙂").unwrap();
        assert_eq!(d.text(p).unwrap(), "hello 世界🙂");
        d.delete_text(p, 0, 6).unwrap();
        assert_eq!(d.text(p).unwrap(), "世界🙂");
    }

    #[test]
    fn peritext_marks_and_expanding() {
        let mut d = Doc::new(1).unwrap();
        let p = d.create_block("paragraph", ROOT, usize::MAX).unwrap().id();
        d.insert_text(p, 0, "abcdef").unwrap();
        d.format(p, 0, 4, "bold", Some("true"), None).unwrap();
        d.format(p, 2, 6, "bold", None, None).unwrap();
        let spans = d.compute_spans(p).unwrap();
        assert_eq!(spans.len(), 2);
        assert_eq!(spans[0].text, "ab");
        assert_eq!(spans[0].marks.get("bold").map(String::as_str), Some("true"));
        assert_eq!(spans[1].text, "cdef");
        assert!(spans[1].marks.is_empty());
    }

    #[test]
    fn compact_at_barrier_preserves_anchors_and_descendants() {
        let mut d = Doc::new(1).unwrap();
        let p = d.create_block("paragraph", ROOT, usize::MAX).unwrap().id();
        let ins1 = d.insert_text(p, 0, "ab").unwrap().unwrap().id();
        let ins2 = d.insert_text(p, 2, "c").unwrap().unwrap().id();
        d.format(p, 0, 1, "bold", Some("true"), None).unwrap();
        d.delete_text(p, 0, 2).unwrap();
        assert_eq!(
            d.tombstone_stats(),
            TombstoneStats {
                live_chars: 1,
                tombstones: 2
            }
        );
        // ins1 (clock=2) is anchored by bold; ins1+1 (clock=3) has ins2 (live) as child.
        assert_eq!(d.compact_at_barrier(ins2.clock), 0);
        // `bold` is an expanding mark on [0, 1) of "abc":
        // start = (clock=2, side=0), end = (clock=3, side=0).
        // So both 'a' and 'b' are anchored; only 'c' can be pruned.
        d.delete_text(p, 0, 1).unwrap();
        let barrier = d.lamport();
        assert_eq!(d.compact_at_barrier(barrier), 1);
        assert_eq!(
            d.tombstone_stats(),
            TombstoneStats {
                live_chars: 0,
                tombstones: 2
            }
        );
        let _ = ins1;
    }

    #[test]
    fn read_only_projection_roundtrip() {
        let mut d = Doc::new(1).unwrap();
        let p = d.create_block("paragraph", ROOT, usize::MAX).unwrap().id();
        d.set_prop(p, "secret", "redact-me").unwrap();
        d.insert_text(p, 0, "Hello 世界").unwrap();
        d.format(p, 0, 5, "bold", Some("true"), None).unwrap();

        let mut view = d.read_only_projection_view().unwrap();
        view.blocks[0].props.remove("secret");
        let mut proj = d.read_only_projection(&view).unwrap();
        assert_eq!(proj.view(), view);
        let bytes = proj.encode_state().unwrap();
        let mut decoded = Doc::from_state(9, &bytes).unwrap();
        assert_eq!(decoded.view(), view);
    }
}
