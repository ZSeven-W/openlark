//! Experimental 2D collaborative Table CRDT (`CollabTable`), Lamport ID
//! allocator (`TableIdAllocator`), and `ttable` binary payload codec (`MAGIC = 0x54`).

use std::collections::{BTreeMap, HashMap, HashSet};

use serde::{Deserialize, Serialize};

use crate::doc::Doc;
use crate::error::CollabError;
use crate::id::{cmp_id, OpId, MAX_SAFE_INT};

/// Binary `ttable` payload header magic `'T'` (`0x54`).
pub const TABLE_MAGIC: u8 = 0x54;

/// Binary `ttable` payload header version.
pub const TABLE_VERSION: u8 = 1;

const SNAPSHOT_OVERHEAD: usize = 22;

/// Table axis identifier.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum TableAxis {
    Row,
    Column,
}

/// Supported rich-text mark keys inside table cells.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum TableMarkKey {
    Bold,
    Italic,
    Underline,
    Strike,
    Color,
}

impl TableMarkKey {
    pub fn as_str(self) -> &'static str {
        match self {
            TableMarkKey::Bold => "bold",
            TableMarkKey::Italic => "italic",
            TableMarkKey::Underline => "underline",
            TableMarkKey::Strike => "strike",
            TableMarkKey::Color => "color",
        }
    }
}

/// Validates a table mark `(key, value)` pair matching `validTableMarkValue`.
pub fn valid_table_mark_value(key: TableMarkKey, value: Option<&str>) -> bool {
    match value {
        None => true,
        Some(v) => match key {
            TableMarkKey::Color => {
                let bytes = v.as_bytes();
                bytes.len() == 7
                    && bytes[0] == b'#'
                    && bytes[1..]
                        .iter()
                        .all(|b| matches!(b, b'0'..=b'9' | b'A'..=b'F'))
            }
            _ => v == "1",
        },
    }
}

/// Operations on a `CollabTable`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind")]
pub enum TableOp {
    #[serde(rename = "axis-insert")]
    AxisInsert {
        id: OpId,
        axis: TableAxis,
        after: Option<OpId>,
    },
    #[serde(rename = "axis-delete")]
    AxisDelete {
        id: OpId,
        axis: TableAxis,
        target: OpId,
    },
    #[serde(rename = "text-insert")]
    TextInsert {
        id: OpId,
        row: OpId,
        column: OpId,
        after: Option<OpId>,
        #[serde(rename = "char")]
        ch: String,
    },
    #[serde(rename = "text-delete")]
    TextDelete {
        id: OpId,
        row: OpId,
        column: OpId,
        target: OpId,
    },
    #[serde(rename = "text-mark")]
    TextMark {
        id: OpId,
        row: OpId,
        column: OpId,
        target: OpId,
        key: TableMarkKey,
        value: Option<String>,
    },
}

impl TableOp {
    pub fn id(&self) -> OpId {
        match self {
            TableOp::AxisInsert { id, .. }
            | TableOp::AxisDelete { id, .. }
            | TableOp::TextInsert { id, .. }
            | TableOp::TextDelete { id, .. }
            | TableOp::TextMark { id, .. } => *id,
        }
    }
}

/// A visible character and its active marks inside a table cell.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TableRichChar {
    pub id: OpId,
    pub text: String,
    pub marks: BTreeMap<TableMarkKey, String>,
}

/// Register value and version for a single character mark.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TableMarkState {
    pub value: Option<String>,
    pub version: Option<OpId>,
}

/// Local admission budgets for `CollabTable`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TableLimits {
    pub max_rows: usize,
    pub max_columns: usize,
    pub max_grid_cells: usize,
    pub max_characters_per_cell: usize,
    pub max_operations: usize,
    pub max_pending: usize,
    pub max_operation_bytes: usize,
    pub max_snapshot_bytes: usize,
}

pub const DEFAULT_TABLE_LIMITS: TableLimits = TableLimits {
    max_rows: 10_000,
    max_columns: 256,
    max_grid_cells: 1_000_000,
    max_characters_per_cell: 100_000,
    max_operations: 200_000,
    max_pending: 10_000,
    max_operation_bytes: 512,
    max_snapshot_bytes: 33_554_432,
};

/// Lamport operation ID allocator for `CollabTable`.
#[derive(Debug, Clone)]
pub struct TableIdAllocator {
    client_id: u64,
    local_clock: u64,
}

impl TableIdAllocator {
    pub fn new(client_id: u64) -> Result<Self, CollabError> {
        if client_id == 0 || client_id > MAX_SAFE_INT {
            return Err(CollabError::InvalidClientId(client_id));
        }
        Ok(Self {
            client_id,
            local_clock: 0,
        })
    }

    pub fn observe(&mut self, id: OpId) {
        if id.clock > self.local_clock {
            self.local_clock = id.clock;
        }
    }

    pub fn allocate(&mut self, count: u64) -> Result<Vec<OpId>, CollabError> {
        if count == 0 || count > MAX_SAFE_INT - self.local_clock {
            return Err(CollabError::ClockOverflow);
        }
        let mut ids = Vec::with_capacity(count as usize);
        for _ in 0..count {
            self.local_clock += 1;
            ids.push(OpId {
                client: self.client_id,
                clock: self.local_clock,
            });
        }
        Ok(ids)
    }

    pub fn next_id(&mut self) -> Result<OpId, CollabError> {
        Ok(self.allocate(1)?[0])
    }

    /// Allocates IDs directly from a parent `Doc`'s Lamport clock.
    pub fn allocate_in_doc(doc: &mut Doc, count: u64) -> Result<Vec<OpId>, CollabError> {
        doc.allocate_op_ids(count)
    }
}

/// Encodes `TableOp`s into a binary `ttable` wire payload (`[0x54, 0x01, ...json]`).
pub fn encode_table_ops(ops: &[TableOp]) -> Result<Vec<u8>, CollabError> {
    let json = serde_json::to_vec(ops).map_err(|e| CollabError::Table(e.to_string()))?;
    let mut out = Vec::with_capacity(2 + json.len());
    out.push(TABLE_MAGIC);
    out.push(TABLE_VERSION);
    out.extend_from_slice(&json);
    Ok(out)
}

/// Decodes a binary `ttable` wire payload back into `Vec<TableOp>`.
pub fn decode_table_ops(
    bytes: &[u8],
    max_bytes: Option<usize>,
) -> Result<Vec<TableOp>, CollabError> {
    let max_b = max_bytes.unwrap_or(4 * 1024 * 1024);
    if bytes.len() < 2 || bytes.len() > max_b {
        return Err(CollabError::Table("invalid ttable payload size".into()));
    }
    if bytes[0] != TABLE_MAGIC {
        return Err(CollabError::BadMagic(bytes[0]));
    }
    if bytes[1] != TABLE_VERSION {
        return Err(CollabError::UnsupportedVersion(bytes[1]));
    }
    serde_json::from_slice(&bytes[2..]).map_err(|e| CollabError::Table(e.to_string()))
}

#[derive(Debug, Clone)]
struct AxisNode {
    id: OpId,
    after: Option<OpId>,
    deleted: bool,
}

#[derive(Debug, Clone)]
struct TextNode {
    id: OpId,
    after: Option<OpId>,
    deleted: bool,
    ch: char,
    marks: BTreeMap<TableMarkKey, (OpId, Option<String>)>,
}

#[derive(Debug, Default, Clone)]
struct Cell {
    chars: HashMap<OpId, TextNode>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum EntryState {
    Pending,
    Applied,
    Rejected(String),
}

#[derive(Debug, Clone)]
struct Entry {
    op: TableOp,
    signature: String,
    state: EntryState,
}

enum Dependency {
    Ready,
    Missing(OpId),
    Rejected(&'static str),
}

/// 2D RGA row/column axes + per-cell RGA characters + LWW marks.
#[derive(Debug, Clone)]
pub struct CollabTable {
    rows: HashMap<OpId, AxisNode>,
    columns: HashMap<OpId, AxisNode>,
    cells: HashMap<(OpId, OpId), Cell>,
    entries: HashMap<OpId, Entry>,
    limits: TableLimits,
    pending: usize,
    observed_clock: u64,
    reserved_rows: usize,
    reserved_columns: usize,
    reserved_characters: HashMap<(OpId, OpId), usize>,
    reserved_snapshot_bytes: usize,
    waiters: HashMap<OpId, HashSet<OpId>>,
    blocked_on: HashMap<OpId, OpId>,
    components: HashMap<OpId, OpId>,
    ranks: HashMap<OpId, usize>,
}

impl Default for CollabTable {
    fn default() -> Self {
        Self::new(DEFAULT_TABLE_LIMITS).expect("default limits are valid")
    }
}

impl CollabTable {
    pub fn new(limits: TableLimits) -> Result<Self, CollabError> {
        validate_limits(&limits)?;
        Ok(Self {
            rows: HashMap::new(),
            columns: HashMap::new(),
            cells: HashMap::new(),
            entries: HashMap::new(),
            limits,
            pending: 0,
            observed_clock: 0,
            reserved_rows: 0,
            reserved_columns: 0,
            reserved_characters: HashMap::new(),
            reserved_snapshot_bytes: SNAPSHOT_OVERHEAD,
            waiters: HashMap::new(),
            blocked_on: HashMap::new(),
            components: HashMap::new(),
            ranks: HashMap::new(),
        })
    }

    pub fn pending_count(&self) -> usize {
        self.pending
    }

    pub fn max_clock(&self) -> u64 {
        self.observed_clock
    }

    pub fn rejected(&self) -> Vec<(OpId, String)> {
        let mut out: Vec<(OpId, String)> = self
            .entries
            .values()
            .filter_map(|e| match &e.state {
                EntryState::Rejected(reason) => Some((e.op.id(), reason.clone())),
                _ => None,
            })
            .collect();
        out.sort_by(|a, b| cmp_id(a.0, b.0));
        out
    }

    /// Applies one table operation. Returns `false` only for an exact retry.
    pub fn apply(&mut self, op: TableOp) -> Result<bool, CollabError> {
        self.admit(op, self.limits.max_pending)
    }

    fn admit(&mut self, op: TableOp, pending_limit: usize) -> Result<bool, CollabError> {
        validate_table_op(&op)?;
        let key = op.id();
        let signature =
            serde_json::to_string(&op).map_err(|e| CollabError::Table(e.to_string()))?;
        if let Some(old) = self.entries.get(&key) {
            if old.signature != signature {
                return Err(CollabError::Table(format!(
                    "table operation identity conflict: {}",
                    key
                )));
            }
            return Ok(false);
        }

        let budget = operation_budget(&op);
        if budget > self.limits.max_operation_bytes {
            return Err(CollabError::TableLimit("maxOperationBytes"));
        }
        if self.entries.len() >= self.limits.max_operations {
            return Err(CollabError::TableLimit("maxOperations"));
        }
        if self.reserved_snapshot_bytes + budget + 1 > self.limits.max_snapshot_bytes {
            return Err(CollabError::TableLimit("maxSnapshotBytes"));
        }
        let mut rows = self.reserved_rows;
        let mut columns = self.reserved_columns;
        if let TableOp::AxisInsert { axis, .. } = &op {
            match axis {
                TableAxis::Row => {
                    rows += 1;
                    if rows > self.limits.max_rows {
                        return Err(CollabError::TableLimit("maxRows"));
                    }
                }
                TableAxis::Column => {
                    columns += 1;
                    if columns > self.limits.max_columns {
                        return Err(CollabError::TableLimit("maxColumns"));
                    }
                }
            }
            if rows > 0 && columns > self.limits.max_grid_cells / rows {
                return Err(CollabError::TableLimit("maxGridCells"));
            }
        }
        if let TableOp::TextInsert { row, column, .. } = &op {
            let cur = self
                .reserved_characters
                .get(&(*row, *column))
                .copied()
                .unwrap_or(0);
            if cur >= self.limits.max_characters_per_cell {
                return Err(CollabError::TableLimit("maxCharactersPerCell"));
            }
        }

        let dep = self.dependency(&op);
        if matches!(dep, Dependency::Missing(_)) && self.pending >= pending_limit {
            return Err(CollabError::TableLimit("maxPending"));
        }

        self.reserved_rows = rows;
        self.reserved_columns = columns;
        self.reserved_snapshot_bytes += budget + 1;
        if let TableOp::TextInsert { row, column, .. } = &op {
            *self.reserved_characters.entry((*row, *column)).or_insert(0) += 1;
        }

        let state = match &dep {
            Dependency::Ready => EntryState::Applied,
            Dependency::Missing(_) => EntryState::Pending,
            Dependency::Rejected(reason) => EntryState::Rejected((*reason).to_owned()),
        };
        self.entries.insert(
            key,
            Entry {
                op: op.clone(),
                signature,
                state,
            },
        );
        self.observed_clock = self.observed_clock.max(key.clock);

        let mut queue = vec![key];
        let mut cycles = Vec::new();
        match dep {
            Dependency::Ready => self.integrate(&op),
            Dependency::Missing(dep_id) => {
                self.pending += 1;
                self.register_wait(key, dep_id, &mut cycles);
            }
            Dependency::Rejected(_) => {}
        }
        self.wake(&mut queue, &mut cycles);
        Ok(true)
    }

    fn axis_map(&self, axis: TableAxis) -> &HashMap<OpId, AxisNode> {
        match axis {
            TableAxis::Row => &self.rows,
            TableAxis::Column => &self.columns,
        }
    }

    fn axis_map_mut(&mut self, axis: TableAxis) -> &mut HashMap<OpId, AxisNode> {
        match axis {
            TableAxis::Row => &mut self.rows,
            TableAxis::Column => &mut self.columns,
        }
    }

    fn known_wrong_type(&self, id: OpId, expected: WrongTypeTarget) -> bool {
        let Some(entry) = self.entries.get(&id) else {
            return false;
        };
        if matches!(entry.state, EntryState::Rejected(_)) {
            return true;
        }
        match (&entry.op, expected) {
            (TableOp::AxisInsert { axis, .. }, WrongTypeTarget::Axis(exp)) => *axis != exp,
            (_, WrongTypeTarget::Axis(_)) => true,
            (TableOp::TextInsert { row, column, .. }, WrongTypeTarget::Cell(er, ec)) => {
                *row != er || *column != ec
            }
            (_, WrongTypeTarget::Cell(_, _)) => true,
        }
    }

    fn dependency(&self, op: &TableOp) -> Dependency {
        match op {
            TableOp::AxisInsert { axis, after, .. } => match after {
                None => Dependency::Ready,
                Some(dep) => {
                    if self.axis_map(*axis).contains_key(dep) {
                        Dependency::Ready
                    } else if self.known_wrong_type(*dep, WrongTypeTarget::Axis(*axis)) {
                        Dependency::Rejected("axis dependency has wrong type")
                    } else {
                        Dependency::Missing(*dep)
                    }
                }
            },
            TableOp::AxisDelete { axis, target, .. } => {
                if self.axis_map(*axis).contains_key(target) {
                    Dependency::Ready
                } else if self.known_wrong_type(*target, WrongTypeTarget::Axis(*axis)) {
                    Dependency::Rejected("axis dependency has wrong type")
                } else {
                    Dependency::Missing(*target)
                }
            }
            TableOp::TextInsert {
                row, column, after, ..
            } => self.cell_dependency(*row, *column, *after),
            TableOp::TextDelete {
                row,
                column,
                target,
                ..
            }
            | TableOp::TextMark {
                row,
                column,
                target,
                ..
            } => self.cell_dependency(*row, *column, Some(*target)),
        }
    }

    fn cell_dependency(&self, row: OpId, column: OpId, dep: Option<OpId>) -> Dependency {
        if !self.rows.contains_key(&row) {
            return if self.known_wrong_type(row, WrongTypeTarget::Axis(TableAxis::Row)) {
                Dependency::Rejected("cell axis has wrong type")
            } else {
                Dependency::Missing(row)
            };
        }
        if !self.columns.contains_key(&column) {
            return if self.known_wrong_type(column, WrongTypeTarget::Axis(TableAxis::Column)) {
                Dependency::Rejected("cell axis has wrong type")
            } else {
                Dependency::Missing(column)
            };
        }
        let Some(dep_id) = dep else {
            return Dependency::Ready;
        };
        if self
            .cells
            .get(&(row, column))
            .is_some_and(|c| c.chars.contains_key(&dep_id))
        {
            Dependency::Ready
        } else if self.known_wrong_type(dep_id, WrongTypeTarget::Cell(row, column)) {
            Dependency::Rejected("character dependency belongs to another cell")
        } else {
            Dependency::Missing(dep_id)
        }
    }

    fn integrate(&mut self, op: &TableOp) {
        match op {
            TableOp::AxisInsert { id, axis, after } => {
                self.axis_map_mut(*axis).insert(
                    *id,
                    AxisNode {
                        id: *id,
                        after: *after,
                        deleted: false,
                    },
                );
            }
            TableOp::AxisDelete { axis, target, .. } => {
                if let Some(node) = self.axis_map_mut(*axis).get_mut(target) {
                    node.deleted = true;
                }
            }
            TableOp::TextInsert {
                id,
                row,
                column,
                after,
                ch,
            } => {
                let c = ch.chars().next().unwrap();
                let cell = self.cells.entry((*row, *column)).or_default();
                cell.chars.insert(
                    *id,
                    TextNode {
                        id: *id,
                        after: *after,
                        deleted: false,
                        ch: c,
                        marks: BTreeMap::new(),
                    },
                );
            }
            TableOp::TextDelete {
                row,
                column,
                target,
                ..
            } => {
                if let Some(cell) = self.cells.get_mut(&(*row, *column)) {
                    if let Some(node) = cell.chars.get_mut(target) {
                        node.deleted = true;
                    }
                }
            }
            TableOp::TextMark {
                id,
                row,
                column,
                target,
                key,
                value,
            } => {
                if let Some(cell) = self.cells.get_mut(&(*row, *column)) {
                    if let Some(node) = cell.chars.get_mut(target) {
                        let replace = match node.marks.get(key) {
                            None => true,
                            Some((cur_id, _)) => cmp_id(*id, *cur_id).is_gt(),
                        };
                        if replace {
                            node.marks.insert(*key, (*id, value.clone()));
                        }
                    }
                }
            }
        }
    }

    fn component(&mut self, mut key: OpId) -> OpId {
        self.components.entry(key).or_insert(key);
        let mut root = key;
        while self.components[&root] != root {
            root = self.components[&root];
        }
        while key != root {
            let next = self.components[&key];
            self.components.insert(key, root);
            key = next;
        }
        root
    }

    fn unindex(&mut self, key: OpId) {
        if let Some(dep) = self.blocked_on.remove(&key) {
            if let Some(set) = self.waiters.get_mut(&dep) {
                set.remove(&key);
                if set.is_empty() {
                    self.waiters.remove(&dep);
                }
            }
        }
    }

    fn register_wait(&mut self, key: OpId, dependency: OpId, cycles: &mut Vec<OpId>) {
        self.blocked_on.insert(key, dependency);
        self.waiters.entry(dependency).or_default().insert(key);
        let mut left = self.component(key);
        let mut right = self.component(dependency);
        if left != right {
            let lr = self.ranks.get(&left).copied().unwrap_or(0);
            let rr = self.ranks.get(&right).copied().unwrap_or(0);
            if lr < rr {
                std::mem::swap(&mut left, &mut right);
            }
            self.components.insert(right, left);
            if lr == rr {
                self.ranks.insert(left, lr + 1);
            }
            return;
        }
        cycles.push(key);
    }

    fn reject_cycle(&mut self, key: OpId, queue: &mut Vec<OpId>) {
        let mut positions = HashMap::new();
        let mut path = Vec::new();
        let mut cursor = Some(key);
        while let Some(cur) = cursor {
            if positions.contains_key(&cur) {
                break;
            }
            positions.insert(cur, path.len());
            path.push(cur);
            cursor = self.blocked_on.get(&cur).copied();
        }
        let Some(start) = cursor.and_then(|c| positions.get(&c).copied()) else {
            return;
        };
        for &member in &path[start..] {
            self.unindex(member);
            self.pending -= 1;
            if let Some(entry) = self.entries.get_mut(&member) {
                entry.state = EntryState::Rejected("cyclic dependency".into());
            }
            queue.push(member);
        }
    }

    fn wake(&mut self, queue: &mut Vec<OpId>, cycles: &mut Vec<OpId>) {
        let mut i = 0usize;
        let mut candidate = 0usize;
        while i < queue.len() || candidate < cycles.len() {
            if i >= queue.len() {
                let cand = cycles[candidate];
                candidate += 1;
                self.reject_cycle(cand, queue);
                continue;
            }
            let finished_id = queue[i];
            i += 1;
            let mut dependents: Vec<OpId> = self
                .waiters
                .get(&finished_id)
                .map(|s| s.iter().copied().collect())
                .unwrap_or_default();
            dependents.sort_by(|a, b| cmp_id(*a, *b));
            for key in dependents {
                self.unindex(key);
                let op = self.entries[&key].op.clone();
                let dep = self.dependency(&op);
                match dep {
                    Dependency::Missing(dep_id) => {
                        self.register_wait(key, dep_id, cycles);
                    }
                    Dependency::Ready => {
                        self.pending -= 1;
                        if let Some(entry) = self.entries.get_mut(&key) {
                            entry.state = EntryState::Applied;
                        }
                        self.integrate(&op);
                        queue.push(key);
                    }
                    Dependency::Rejected(reason) => {
                        self.pending -= 1;
                        if let Some(entry) = self.entries.get_mut(&key) {
                            entry.state = EntryState::Rejected(reason.to_owned());
                        }
                        queue.push(key);
                    }
                }
            }
        }
    }

    /// Returns ordered axis IDs (excluding tombstones unless `include_deleted` is true).
    pub fn axis_ids(&self, axis: TableAxis, include_deleted: bool) -> Vec<OpId> {
        let nodes = ordered_axis(self.axis_map(axis));
        nodes
            .into_iter()
            .filter(|n| include_deleted || !n.deleted)
            .map(|n| n.id)
            .collect()
    }

    /// Returns visible text of cell `(row, column)`, or `None` if row/col missing/deleted.
    pub fn cell_text(&self, row: OpId, column: OpId, include_deleted: bool) -> Option<String> {
        let r = self.rows.get(&row)?;
        let c = self.columns.get(&column)?;
        if !include_deleted && (r.deleted || c.deleted) {
            return None;
        }
        let Some(cell) = self.cells.get(&(row, column)) else {
            return Some(String::new());
        };
        let nodes = ordered_text(&cell.chars);
        Some(
            nodes
                .into_iter()
                .filter(|n| !n.deleted)
                .map(|n| n.ch)
                .collect(),
        )
    }

    /// Returns visible rich characters of cell `(row, column)`.
    pub fn cell_rich(
        &self,
        row: OpId,
        column: OpId,
        include_deleted: bool,
    ) -> Option<Vec<TableRichChar>> {
        let r = self.rows.get(&row)?;
        let c = self.columns.get(&column)?;
        if !include_deleted && (r.deleted || c.deleted) {
            return None;
        }
        let Some(cell) = self.cells.get(&(row, column)) else {
            return Some(Vec::new());
        };
        let nodes = ordered_text(&cell.chars);
        Some(
            nodes
                .into_iter()
                .filter(|n| !n.deleted)
                .map(|n| {
                    let mut marks = BTreeMap::new();
                    for (&k, (_, val_opt)) in &n.marks {
                        if let Some(v) = val_opt {
                            marks.insert(k, v.clone());
                        }
                    }
                    TableRichChar {
                        id: n.id,
                        text: n.ch.to_string(),
                        marks,
                    }
                })
                .collect(),
        )
    }

    /// Returns the mark register state for character `target` in cell `(row, column)`.
    pub fn cell_mark(
        &self,
        row: OpId,
        column: OpId,
        target: OpId,
        key: TableMarkKey,
        include_deleted: bool,
    ) -> Option<TableMarkState> {
        let r = self.rows.get(&row)?;
        let c = self.columns.get(&column)?;
        if !include_deleted && (r.deleted || c.deleted) {
            return None;
        }
        let node = self.cells.get(&(row, column))?.chars.get(&target)?;
        if node.deleted {
            return None;
        }
        match node.marks.get(&key) {
            Some((id, val)) => Some(TableMarkState {
                value: val.clone(),
                version: Some(*id),
            }),
            None => Some(TableMarkState {
                value: None,
                version: None,
            }),
        }
    }

    /// Materializes a 2D grid of visible cell strings (`rows x columns`).
    pub fn view(&self) -> Vec<Vec<String>> {
        let cols = self.axis_ids(TableAxis::Column, false);
        self.axis_ids(TableAxis::Row, false)
            .into_iter()
            .map(|r| {
                cols.iter()
                    .map(|&c| self.cell_text(r, c, false).unwrap_or_default())
                    .collect()
            })
            .collect()
    }

    /// Serializes the full operation ledger (applied, pending, and rejected) as canonical JSON.
    pub fn snapshot(&self) -> String {
        let mut ops: Vec<&TableOp> = self.entries.values().map(|e| &e.op).collect();
        ops.sort_by(|a, b| cmp_id(a.id(), b.id()));
        let has_marks = ops.iter().any(|op| matches!(op, TableOp::TextMark { .. }));
        #[derive(Serialize)]
        struct SnapshotOut<'a> {
            version: u8,
            ops: Vec<&'a TableOp>,
        }
        serde_json::to_string(&SnapshotOut {
            version: if has_marks { 2 } else { 1 },
            ops,
        })
        .expect("serializing TableOp snapshot cannot fail")
    }

    /// Clones this table with identical admission limits.
    pub fn fork(&self) -> Result<CollabTable, CollabError> {
        CollabTable::from_snapshot(&self.snapshot(), Some(self.limits))
    }

    /// Reconstructs a `CollabTable` from a validated strict JSON snapshot.
    pub fn from_snapshot(
        snapshot: &str,
        limits: Option<TableLimits>,
    ) -> Result<CollabTable, CollabError> {
        let checked = limits.unwrap_or(DEFAULT_TABLE_LIMITS);
        validate_limits(&checked)?;
        if snapshot.len() > checked.max_snapshot_bytes {
            return Err(CollabError::TableLimit("maxSnapshotBytes"));
        }
        scan_strict_table_snapshot_json(snapshot, checked.max_operations)?;

        #[derive(Deserialize)]
        #[serde(deny_unknown_fields)]
        struct SnapshotIn {
            version: u8,
            ops: Vec<TableOp>,
        }
        let parsed: SnapshotIn = serde_json::from_str(snapshot)
            .map_err(|e| CollabError::Table(format!("invalid table snapshot: {e}")))?;
        if parsed.version != 1 && parsed.version != 2 {
            return Err(CollabError::Table("invalid table snapshot version".into()));
        }
        if parsed.version == 1
            && parsed
                .ops
                .iter()
                .any(|op| matches!(op, TableOp::TextMark { .. }))
        {
            return Err(CollabError::Table(
                "table marks require snapshot version 2".into(),
            ));
        }
        let mut table = CollabTable::new(checked)?;
        for op in parsed.ops {
            table.admit(op, checked.max_operations)?;
        }
        if table.pending > checked.max_pending {
            return Err(CollabError::TableLimit("maxPending"));
        }
        Ok(table)
    }
}

#[derive(Clone, Copy)]
enum WrongTypeTarget {
    Axis(TableAxis),
    Cell(OpId, OpId),
}

fn validate_limits(limits: &TableLimits) -> Result<(), CollabError> {
    let vals = [
        limits.max_rows,
        limits.max_columns,
        limits.max_grid_cells,
        limits.max_characters_per_cell,
        limits.max_operations,
        limits.max_pending,
        limits.max_operation_bytes,
        limits.max_snapshot_bytes,
    ];
    if vals.iter().any(|&v| v == 0 || (v as u64) > MAX_SAFE_INT) {
        return Err(CollabError::Table(
            "table limits must be positive safe integers".into(),
        ));
    }
    if limits.max_snapshot_bytes < SNAPSHOT_OVERHEAD {
        return Err(CollabError::TableLimit("maxSnapshotBytes"));
    }
    Ok(())
}

fn validate_table_id(id: OpId) -> Result<(), CollabError> {
    if id.client == 0 || id.client > MAX_SAFE_INT || id.clock == 0 || id.clock > MAX_SAFE_INT {
        return Err(CollabError::Table(
            "table operation IDs must be positive safe integers".into(),
        ));
    }
    Ok(())
}

fn validate_table_op(op: &TableOp) -> Result<(), CollabError> {
    validate_table_id(op.id())?;
    match op {
        TableOp::AxisInsert { id, after, .. } => {
            if let Some(a) = after {
                validate_table_id(*a)?;
                if a == id {
                    return Err(CollabError::Table("axis cannot follow itself".into()));
                }
            }
        }
        TableOp::AxisDelete { id, target, .. } => {
            validate_table_id(*target)?;
            if target == id {
                return Err(CollabError::Table("delete cannot target itself".into()));
            }
        }
        TableOp::TextInsert {
            id,
            row,
            column,
            after,
            ch,
        } => {
            validate_table_id(*row)?;
            validate_table_id(*column)?;
            if let Some(a) = after {
                validate_table_id(*a)?;
                if a == id {
                    return Err(CollabError::Table("invalid text identity".into()));
                }
            }
            if row == id || column == id {
                return Err(CollabError::Table("invalid text identity".into()));
            }
            if ch.chars().count() != 1 {
                return Err(CollabError::Table(
                    "text insertion must contain one Unicode scalar".into(),
                ));
            }
        }
        TableOp::TextDelete {
            id,
            row,
            column,
            target,
        } => {
            validate_table_id(*row)?;
            validate_table_id(*column)?;
            validate_table_id(*target)?;
            if target == id || row == id || column == id {
                return Err(CollabError::Table("invalid delete identity".into()));
            }
        }
        TableOp::TextMark {
            id,
            row,
            column,
            target,
            key,
            value,
        } => {
            validate_table_id(*row)?;
            validate_table_id(*column)?;
            validate_table_id(*target)?;
            if target == id || row == id || column == id {
                return Err(CollabError::Table("invalid mark identity".into()));
            }
            if !valid_table_mark_value(*key, value.as_deref()) {
                return Err(CollabError::Table("invalid table text mark".into()));
            }
        }
    }
    Ok(())
}

fn operation_budget(op: &TableOp) -> usize {
    let mut ids = 1usize;
    match op {
        TableOp::AxisInsert { after, .. } => {
            if after.is_some() {
                ids += 1;
            }
        }
        TableOp::AxisDelete { .. } => ids += 1,
        TableOp::TextInsert { after, .. } => {
            ids += 2 + usize::from(after.is_some());
        }
        TableOp::TextDelete { .. } | TableOp::TextMark { .. } => ids += 3,
    }
    let extra = match op {
        TableOp::TextInsert { ch, .. } => ch.len(),
        TableOp::TextMark { key, value, .. } => {
            key.as_str().len() + value.as_deref().map_or(0, str::len)
        }
        _ => 0,
    };
    128 + 64 * ids + extra
}

fn ordered_axis(nodes: &HashMap<OpId, AxisNode>) -> Vec<&AxisNode> {
    let mut children: HashMap<Option<OpId>, Vec<&AxisNode>> = HashMap::new();
    for n in nodes.values() {
        children.entry(n.after).or_default().push(n);
    }
    for siblings in children.values_mut() {
        siblings.sort_by(|a, b| cmp_id(b.id, a.id));
    }
    let mut out = Vec::with_capacity(nodes.len());
    let mut stack: Vec<&AxisNode> = children
        .get(&None)
        .map(|v| v.iter().copied().rev().collect())
        .unwrap_or_default();
    while let Some(n) = stack.pop() {
        out.push(n);
        if let Some(nested) = children.get(&Some(n.id)) {
            for &c in nested.iter().rev() {
                stack.push(c);
            }
        }
    }
    out
}

fn ordered_text(nodes: &HashMap<OpId, TextNode>) -> Vec<&TextNode> {
    let mut children: HashMap<Option<OpId>, Vec<&TextNode>> = HashMap::new();
    for n in nodes.values() {
        children.entry(n.after).or_default().push(n);
    }
    for siblings in children.values_mut() {
        siblings.sort_by(|a, b| cmp_id(b.id, a.id));
    }
    let mut out = Vec::with_capacity(nodes.len());
    let mut stack: Vec<&TextNode> = children
        .get(&None)
        .map(|v| v.iter().copied().rev().collect())
        .unwrap_or_default();
    while let Some(n) = stack.pop() {
        out.push(n);
        if let Some(nested) = children.get(&Some(n.id)) {
            for &c in nested.iter().rev() {
                stack.push(c);
            }
        }
    }
    out
}

/// Strict JSON scanner rejecting duplicate object keys, excessive nesting (`>= 128`),
/// and oversized arrays before `serde_json` allocates.
fn scan_strict_table_snapshot_json(text: &str, max_array_items: usize) -> Result<(), CollabError> {
    struct Scanner<'a> {
        bytes: &'a [u8],
        pos: usize,
        max_array_items: usize,
    }
    impl<'a> Scanner<'a> {
        fn space(&mut self) {
            while self.pos < self.bytes.len()
                && matches!(self.bytes[self.pos], b' ' | b'\t' | b'\r' | b'\n')
            {
                self.pos += 1;
            }
        }
        fn parse_string(&mut self) -> Result<String, CollabError> {
            if self.pos >= self.bytes.len() || self.bytes[self.pos] != b'"' {
                return Err(CollabError::Table("invalid snapshot JSON".into()));
            }
            let start = self.pos;
            self.pos += 1;
            let mut closed = false;
            while self.pos < self.bytes.len() {
                let b = self.bytes[self.pos];
                if b == b'"' {
                    self.pos += 1;
                    closed = true;
                    break;
                }
                if b == b'\\' {
                    self.pos += 2;
                    continue;
                }
                self.pos += 1;
            }
            if !closed || self.pos > self.bytes.len() {
                return Err(CollabError::Table("unterminated JSON string".into()));
            }
            let raw = std::str::from_utf8(&self.bytes[start..self.pos])
                .map_err(|_| CollabError::InvalidUtf8)?;
            serde_json::from_str::<String>(raw)
                .map_err(|_| CollabError::Table("invalid JSON string escape".into()))
        }
        fn parse_value(&mut self, depth: usize) -> Result<(), CollabError> {
            self.space();
            if self.pos >= self.bytes.len() {
                return Err(CollabError::Table("unexpected end of JSON".into()));
            }
            match self.bytes[self.pos] {
                b'"' => {
                    self.parse_string()?;
                    Ok(())
                }
                b'{' => {
                    if depth >= 128 {
                        return Err(CollabError::Table("JSON nesting depth exceeded".into()));
                    }
                    self.pos += 1;
                    self.space();
                    if self.bytes.get(self.pos) == Some(&b'}') {
                        self.pos += 1;
                        return Ok(());
                    }
                    let mut keys = HashSet::new();
                    loop {
                        self.space();
                        let key = self.parse_string()?;
                        if !keys.insert(key) {
                            return Err(CollabError::Table(
                                "duplicate object key in table snapshot".into(),
                            ));
                        }
                        self.space();
                        if self.bytes.get(self.pos) != Some(&b':') {
                            return Err(CollabError::Table("expected ':' in JSON".into()));
                        }
                        self.pos += 1;
                        self.parse_value(depth + 1)?;
                        self.space();
                        match self.bytes.get(self.pos) {
                            Some(&b'}') => {
                                self.pos += 1;
                                return Ok(());
                            }
                            Some(&b',') => {
                                self.pos += 1;
                            }
                            _ => return Err(CollabError::Table("expected ',' or '}'".into())),
                        }
                    }
                }
                b'[' => {
                    if depth >= 128 {
                        return Err(CollabError::Table("JSON nesting depth exceeded".into()));
                    }
                    self.pos += 1;
                    self.space();
                    if self.bytes.get(self.pos) == Some(&b']') {
                        self.pos += 1;
                        return Ok(());
                    }
                    let mut count = 0usize;
                    loop {
                        count += 1;
                        if count > self.max_array_items {
                            return Err(CollabError::TableLimit("maxOperations"));
                        }
                        self.parse_value(depth + 1)?;
                        self.space();
                        match self.bytes.get(self.pos) {
                            Some(&b']') => {
                                self.pos += 1;
                                return Ok(());
                            }
                            Some(&b',') => {
                                self.pos += 1;
                            }
                            _ => return Err(CollabError::Table("expected ',' or ']'".into())),
                        }
                    }
                }
                _ => {
                    let rest = &self.bytes[self.pos..];
                    for lit in [b"true".as_slice(), b"false".as_slice(), b"null".as_slice()] {
                        if rest.starts_with(lit) {
                            self.pos += lit.len();
                            return Ok(());
                        }
                    }
                    let start = self.pos;
                    if self.bytes[self.pos] == b'-' {
                        self.pos += 1;
                    }
                    let digits_start = self.pos;
                    while self.pos < self.bytes.len() && self.bytes[self.pos].is_ascii_digit() {
                        self.pos += 1;
                    }
                    if self.pos == digits_start {
                        return Err(CollabError::Table("invalid JSON token".into()));
                    }
                    if self.bytes.get(self.pos) == Some(&b'.') {
                        self.pos += 1;
                        let frac_start = self.pos;
                        while self.pos < self.bytes.len()
                            && self.bytes[self.pos].is_ascii_digit()
                        {
                            self.pos += 1;
                        }
                        if self.pos == frac_start {
                            return Err(CollabError::Table("invalid JSON number".into()));
                        }
                    }
                    if matches!(self.bytes.get(self.pos), Some(b'e' | b'E')) {
                        self.pos += 1;
                        if matches!(self.bytes.get(self.pos), Some(b'+' | b'-')) {
                            self.pos += 1;
                        }
                        let exp_start = self.pos;
                        while self.pos < self.bytes.len()
                            && self.bytes[self.pos].is_ascii_digit()
                        {
                            self.pos += 1;
                        }
                        if self.pos == exp_start {
                            return Err(CollabError::Table("invalid JSON exponent".into()));
                        }
                    }
                    let _ = start;
                    Ok(())
                }
            }
        }
    }

    let mut scanner = Scanner {
        bytes: text.as_bytes(),
        pos: 0,
        max_array_items,
    };
    scanner.parse_value(0)?;
    scanner.space();
    if scanner.pos != scanner.bytes.len() {
        return Err(CollabError::Table("trailing data in snapshot JSON".into()));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn table_rows_cols_cells_and_marks() {
        let mut alloc = TableIdAllocator::new(1).unwrap();
        let mut table = CollabTable::default();
        let r1 = alloc.next_id().unwrap();
        let r2 = alloc.next_id().unwrap();
        let c1 = alloc.next_id().unwrap();
        table
            .apply(TableOp::AxisInsert {
                id: r1,
                axis: TableAxis::Row,
                after: None,
            })
            .unwrap();
        table
            .apply(TableOp::AxisInsert {
                id: r2,
                axis: TableAxis::Row,
                after: Some(r1),
            })
            .unwrap();
        table
            .apply(TableOp::AxisInsert {
                id: c1,
                axis: TableAxis::Column,
                after: None,
            })
            .unwrap();
        let ch_h = alloc.next_id().unwrap();
        let ch_i = alloc.next_id().unwrap();
        table
            .apply(TableOp::TextInsert {
                id: ch_h,
                row: r1,
                column: c1,
                after: None,
                ch: "H".into(),
            })
            .unwrap();
        table
            .apply(TableOp::TextInsert {
                id: ch_i,
                row: r1,
                column: c1,
                after: Some(ch_h),
                ch: "i".into(),
            })
            .unwrap();
        table
            .apply(TableOp::TextMark {
                id: alloc.next_id().unwrap(),
                row: r1,
                column: c1,
                target: ch_h,
                key: TableMarkKey::Bold,
                value: Some("1".into()),
            })
            .unwrap();

        assert_eq!(table.view(), vec![vec!["Hi".to_string()], vec!["".to_string()]]);
        let rich = table.cell_rich(r1, c1, false).unwrap();
        assert_eq!(rich[0].marks.get(&TableMarkKey::Bold).map(String::as_str), Some("1"));
        assert!(rich[1].marks.is_empty());

        let snap = table.snapshot();
        let forked = CollabTable::from_snapshot(&snap, None).unwrap();
        assert_eq!(forked.view(), table.view());
    }

    #[test]
    fn ttable_binary_codec_roundtrip() {
        let ops = vec![
            TableOp::AxisInsert {
                id: OpId { client: 1, clock: 1 },
                axis: TableAxis::Row,
                after: None,
            },
            TableOp::TextMark {
                id: OpId { client: 1, clock: 2 },
                row: OpId { client: 1, clock: 1 },
                column: OpId { client: 1, clock: 3 },
                target: OpId { client: 1, clock: 4 },
                key: TableMarkKey::Color,
                value: Some("#FF00AA".into()),
            },
        ];
        let enc = encode_table_ops(&ops).unwrap();
        assert_eq!(enc[0], TABLE_MAGIC);
        assert_eq!(enc[1], TABLE_VERSION);
        assert_eq!(decode_table_ops(&enc, None).unwrap(), ops);
    }

    #[test]
    fn rejects_duplicate_json_keys_in_snapshot() {
        let bad = r#"{"version":1,"version":1,"ops":[]}"#;
        assert!(CollabTable::from_snapshot(bad, None).is_err());
    }
}
