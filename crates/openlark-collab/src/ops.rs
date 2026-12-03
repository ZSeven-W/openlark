//! CRDT operation definitions matching the TypeScript and Go specifications.

use serde::{Deserialize, Serialize};

use crate::id::{Anchor, OpId, Side};

/// All supported collaborative document operations.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "t", rename_all = "lowercase")]
pub enum Op {
    /// Creates a block under `parent` at fractional-index `pos`.
    BCreate {
        id: OpId,
        parent: OpId,
        pos: String,
        #[serde(rename = "type")]
        block_type: String,
    },
    /// Moves `block` to `(parent, pos)` using LWW on `id`.
    BMove {
        id: OpId,
        block: OpId,
        parent: OpId,
        pos: String,
    },
    /// Sets property `key` on `block` to `value` using LWW on `id`.
    BSet {
        id: OpId,
        block: OpId,
        key: String,
        value: String,
    },
    /// Tombstones `block`.
    BDel { id: OpId, block: OpId },
    /// Inserts `text`; char `i` gets ID `(id.client, id.clock + i)`.
    TIns {
        id: OpId,
        block: OpId,
        parent: OpId,
        side: Side,
        text: String,
    },
    /// Deletes chars `(target.client, target.clock .. target.clock + len - 1)`.
    TDel {
        id: OpId,
        block: OpId,
        target: OpId,
        len: u64,
    },
    /// Formats the span between `start` and `end`; `value: None` removes the mark key.
    Mark {
        id: OpId,
        block: OpId,
        key: String,
        #[serde(default)]
        value: Option<String>,
        start: Anchor,
        end: Anchor,
    },
    /// Opaque experimental-table sub-CRDT payload for `block`.
    TTable {
        id: OpId,
        block: OpId,
        payload: Vec<u8>,
    },
}

impl Op {
    /// Returns the operation's `OpId`.
    pub fn id(&self) -> OpId {
        match self {
            Op::BCreate { id, .. }
            | Op::BMove { id, .. }
            | Op::BSet { id, .. }
            | Op::BDel { id, .. }
            | Op::TIns { id, .. }
            | Op::TDel { id, .. }
            | Op::Mark { id, .. }
            | Op::TTable { id, .. } => *id,
        }
    }

    /// Number of Lamport ticks this op consumes (`text.chars().count()` for `tins`, `1` otherwise).
    pub fn span(&self) -> u64 {
        op_span(self)
    }
}

/// Number of Lamport ticks an op consumes.
pub fn op_span(op: &Op) -> u64 {
    match op {
        Op::TIns { text, .. } => text.chars().count() as u64,
        _ => 1,
    }
}
