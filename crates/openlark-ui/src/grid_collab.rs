//! Shared editing of spreadsheets and bases: applying changes from the server in the
//! right order, and undo that never overwrites what somebody else did since.

use std::collections::HashMap;

use jian_kit::ToastKind;
use jian_ui::prelude::*;
use openlark_core::formula::recalculate_worksheet;
use openlark_core::grid_write::{GridWrite, LOCAL_IDS};
use openlark_core::model::*;

use crate::app_view::{push_capped, set_base_field, OpenLarkAppView};
use crate::i18n::t;

/// One change of a cell by this user.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SheetCellEdit {
    pub doc_id: u64,
    pub sheet_id: u64,
    pub row: usize,
    pub col: usize,
    pub before: String,
    pub after: String,
}

/// One undoable step in a base.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BaseUndo {
    pub doc_id: u64,
    pub before: Vec<BaseRecord>,
    /// Records right after the step. Recorded as soon as the server sends a new
    /// version; until then it is simply the current state.
    pub after: Option<Vec<BaseRecord>>,
}

/// What is known about the server's version of the grids.
#[derive(Debug, Default)]
pub(crate) struct GridCollab {
    server: String,
    /// Newest revision applied, by document.
    revisions: HashMap<u64, u64>,
    /// Records as the server last sent them, by document.
    records: HashMap<u64, Vec<BaseRecord>>,
}

/// Copies the fields that differ between `from` and `to` into `rec`, as long as
/// `rec` still has the value of `from`.
fn replay_fields(rec: &mut BaseRecord, from: &BaseRecord, to: &BaseRecord) {
    macro_rules! replay {
        ($($field:ident),*) => {$(
            if from.$field != to.$field && rec.$field == from.$field {
                rec.$field = to.$field.clone();
            }
        )*};
    }
    replay!(title, owner, priority, estimate_days, due_date, module_tag);
    // These three describe one thing and change together.
    let state = |r: &BaseRecord| (r.status, r.progress, r.done);
    if state(from) != state(to) && state(rec) == state(from) {
        (rec.status, rec.progress, rec.done) = state(to);
    }
}

/// Whether two records agree in everything that is sent when one is created. The
/// server picks the rest.
fn is_copy(a: &BaseRecord, b: &BaseRecord) -> bool {
    a.title == b.title
        && a.priority == b.priority
        && a.progress == b.progress
        && a.owner == b.owner
        && a.status == b.status
        && a.due_date == b.due_date
        && a.module_tag == b.module_tag
}

/// Goes from `after` back to `before`, keeping everything that differs in `now`.
fn revert_records(
    before: &[BaseRecord],
    after: &[BaseRecord],
    now: &[BaseRecord],
) -> Vec<BaseRecord> {
    let find = |list: &[BaseRecord], id: u64| list.iter().find(|r| r.id == id).cloned();
    let mut out: Vec<BaseRecord> = Vec::with_capacity(now.len());
    for rec in now {
        match (find(before, rec.id), find(after, rec.id)) {
            (Some(b), Some(a)) => {
                let mut rec = rec.clone();
                replay_fields(&mut rec, &a, &b);
                out.push(rec);
            }
            // Added by the step. Somebody may have worked on it since.
            (None, Some(a)) if is_copy(&a, rec) => {}
            _ => out.push(rec.clone()),
        }
    }
    for (i, rec) in before.iter().enumerate() {
        if find(after, rec.id).is_none() && find(now, rec.id).is_none() {
            // Deleted by the step: goes back behind its old neighbour.
            let at = before[..i]
                .iter()
                .rev()
                .find_map(|p| out.iter().position(|r| r.id == p.id))
                .map_or(0, |p| p + 1);
            out.insert(at, rec.clone());
        }
    }
    out
}

#[cfg_attr(
    not(any(feature = "native-http", feature = "wasm-http")),
    allow(dead_code)
)]
impl OpenLarkAppView {
    /// Call after the whole workspace was replaced by the server's version.
    pub(crate) fn reset_grid_collab(&mut self) {
        if self.grid_collab.server != self.server_url {
            self.grid_collab.server.clone_from(&self.server_url);
            self.grid_outbox = Default::default();
        }
        let snap = &self.snapshot;
        let sheets = snap.sheets.iter().map(|s| (s.doc_id, s.revision));
        let bases = snap.bases.iter().map(|b| (b.doc_id, b.revision));
        self.grid_collab.revisions = sheets.chain(bases).collect();
        self.grid_collab.records = snap
            .bases
            .iter()
            .map(|b| (b.doc_id, b.records.clone()))
            .collect();
    }

    // ── Spreadsheets ─────────────────────────────────────────────────────────

    /// Takes over a workbook sent by the server, unless a newer one is on screen.
    pub(crate) fn adopt_workbook(&mut self, mut book: SheetWorkbook) -> bool {
        let known = self.grid_collab.revisions.get(&book.doc_id).copied();
        if known.is_some_and(|k| book.revision < k) {
            return false;
        }
        let doc_id = book.doc_id;
        self.grid_collab.revisions.insert(doc_id, book.revision);
        let Some(local) = self.snapshot.sheets.iter_mut().find(|s| s.doc_id == doc_id) else {
            return false;
        };
        for write in self.grid_outbox.pending(doc_id) {
            write.apply_to_workbook(&mut book, local);
        }
        if doc_id == self.active_sheet_doc_id {
            // Stay on the same worksheet, wherever it is now.
            let active = local.sheets.get(self.active_sheet_tab_idx).map(|ws| ws.id);
            let now = book.sheets.iter().position(|ws| Some(ws.id) == active);
            let last = book.sheets.len().saturating_sub(1);
            self.active_sheet_tab_idx = now.unwrap_or(self.active_sheet_tab_idx.min(last));
        }
        *local = book;
        true
    }

    /// Shows the selected cell in the formula bar, unless the user is typing.
    pub(crate) fn refresh_formula_input(&mut self, cx: &mut Context<Self>) {
        if self.sheet_editing_cell.is_none() {
            self.sync_formula_input_from_selected(cx);
        }
    }

    /// Applies cells written by somebody (including this user).
    pub(crate) fn apply_sheet_cells(
        &mut self,
        doc_id: u64,
        sheet_id: u64,
        revision: u64,
        cells: &[CellDelta],
        cx: &mut Context<Self>,
    ) -> bool {
        let known = self
            .grid_collab
            .revisions
            .get(&doc_id)
            .copied()
            .unwrap_or(0);
        if revision != 0 && revision <= known {
            // Already part of the workbook on screen.
            return false;
        }
        let selected = self.selected_cell;
        let tab_idx = self.active_sheet_tab_idx;
        let Some(book) = self.snapshot.sheets.iter_mut().find(|s| s.doc_id == doc_id) else {
            return false;
        };
        let tab = book.sheets.iter().position(|ws| ws.id == sheet_id);
        let missed = revision > known + 1;
        let (Some(tab), false, false) = (tab, cells.is_empty(), missed) else {
            // A worksheet was added or removed, or changes in between are unknown.
            self.refresh_sheet(doc_id);
            self.refresh_formula_input(cx);
            return true;
        };
        let local = book.clone();
        let ws = &mut book.sheets[tab];
        let mut touches_selection = false;
        for delta in cells {
            let (r, c) = parse_a1(&delta.a1).unwrap_or((delta.row, delta.col));
            ws.rows = ws.rows.max(r + 1);
            ws.cols = ws.cols.max(c + 1);
            ws.set_cell_raw(r, c, &delta.raw);
            touches_selection |= (r, c) == selected;
        }
        recalculate_worksheet(ws);
        for write in self.grid_outbox.pending(doc_id) {
            write.apply_to_workbook(book, &local);
        }
        book.revision = revision.max(book.revision);
        self.grid_collab
            .revisions
            .insert(doc_id, revision.max(known));
        // Leave the formula bar alone while the user is typing or looks elsewhere.
        let shown = doc_id == self.active_sheet_doc_id && tab == tab_idx && touches_selection;
        if shown {
            self.refresh_formula_input(cx);
        }
        true
    }

    pub(crate) fn refresh_sheet(&mut self, _doc_id: u64) {
        #[cfg(all(not(target_arch = "wasm32"), feature = "native-http"))]
        if let Ok(client) = openlark_core::client::OpenLarkHttpClient::new(&self.server_url) {
            if let Ok(book) = client.get_sheet(_doc_id) {
                self.adopt_workbook(book);
            }
        }
        #[cfg(all(target_arch = "wasm32", feature = "wasm-http"))]
        if let Some(bridge) = &self.wasm_http {
            bridge.refresh_sheet(_doc_id);
        }
    }

    fn active_worksheet_id(&self) -> Option<u64> {
        let doc_id = self.active_sheet_doc_id;
        let book = self.snapshot.sheets.iter().find(|s| s.doc_id == doc_id)?;
        Some(book.sheets.get(self.active_sheet_tab_idx)?.id)
    }

    pub fn push_sheet_undo(&mut self, row: usize, col: usize, before: String, after: String) {
        let edit = SheetCellEdit {
            doc_id: self.active_sheet_doc_id,
            sheet_id: self.active_worksheet_id().unwrap_or(0),
            row,
            col,
            before,
            after,
        };
        push_capped(&mut self.sheet_undo_stack, edit);
        self.sheet_redo_stack.clear();
    }

    pub fn sheet_undo(&mut self, cx: &mut Context<Self>) {
        let doc_id = self.active_sheet_doc_id;
        let Some(i) = self
            .sheet_undo_stack
            .iter()
            .rposition(|e| e.doc_id == doc_id)
        else {
            return;
        };
        let edit = self.sheet_undo_stack.remove(i);
        if self.replace_cell(&edit, &edit.after, &edit.before, cx) {
            push_capped(&mut self.sheet_redo_stack, edit);
        }
    }

    pub fn sheet_redo(&mut self, cx: &mut Context<Self>) {
        let doc_id = self.active_sheet_doc_id;
        let Some(i) = self
            .sheet_redo_stack
            .iter()
            .rposition(|e| e.doc_id == doc_id)
        else {
            return;
        };
        let edit = self.sheet_redo_stack.remove(i);
        if self.replace_cell(&edit, &edit.before, &edit.after, cx) {
            push_capped(&mut self.sheet_undo_stack, edit);
        }
    }

    /// Writes `new` into the cell of `edit` if it still contains `expected`.
    fn replace_cell(
        &mut self,
        edit: &SheetCellEdit,
        expected: &str,
        new: &str,
        cx: &mut Context<Self>,
    ) -> bool {
        self.sheet_editing_cell = None;
        let books = &self.snapshot.sheets;
        let tab = books
            .iter()
            .find(|s| s.doc_id == edit.doc_id)
            .and_then(|s| s.sheets.iter().position(|ws| ws.id == edit.sheet_id));
        let current = tab.map(|tab| self.current_sheet_cell_raw(tab, edit.row, edit.col));
        let Some(tab) = tab.filter(|_| current.as_deref() == Some(expected)) else {
            let msg = t(self.admin_extras.locale, "sync.undo_overwritten");
            self.push_toast(msg, ToastKind::Info, cx);
            return false;
        };
        self.active_sheet_tab_idx = tab;
        self.selected_cell = (edit.row, edit.col);
        self.apply_sheet_formula(new, cx);
        self.set_formula_input_text(new.to_string(), cx);
        true
    }

    // ── Bases ────────────────────────────────────────────────────────────────

    /// Takes over a table sent by the server. Fields the server has no way to
    /// receive yet keep the value this user gave them.
    pub(crate) fn adopt_base_table(&mut self, mut table: BaseTable) -> bool {
        let doc_id = table.doc_id;
        let known = self.grid_collab.revisions.get(&doc_id).copied();
        if known.is_some_and(|k| table.revision < k) {
            return false;
        }
        self.grid_collab.revisions.insert(doc_id, table.revision);
        let Some(local) = self.snapshot.bases.iter_mut().find(|b| b.doc_id == doc_id) else {
            return false;
        };
        let sent = self
            .grid_collab
            .records
            .insert(doc_id, table.records.clone())
            .unwrap_or_default();
        for rec in &mut table.records {
            let old = sent.iter().find(|r| r.id == rec.id);
            let mine = local.records.iter().find(|r| r.id == rec.id);
            if let (Some(old), Some(mine)) = (old, mine) {
                let unsent = BaseRecord {
                    title: old.title.clone(),
                    status: old.status,
                    progress: old.progress,
                    done: old.done,
                    ..mine.clone()
                };
                replay_fields(rec, old, &unsent);
            }
        }
        for write in self.grid_outbox.pending(doc_id) {
            write.apply_to_table(&mut table, local);
        }
        let step = self
            .base_undo_stack
            .iter_mut()
            .rev()
            .find(|s| s.doc_id == doc_id);
        if let Some(step) = step.filter(|s| s.after.is_none()) {
            if step.before != local.records {
                step.after = Some(local.records.clone());
            } else {
                // Nothing done yet.
                step.before.clone_from(&table.records);
            }
        }
        *local = table;
        true
    }

    pub(crate) fn refresh_base(&mut self, _doc_id: u64) -> bool {
        #[cfg(all(not(target_arch = "wasm32"), feature = "native-http"))]
        if let Ok(client) = openlark_core::client::OpenLarkHttpClient::new(&self.server_url) {
            if let Ok(table) = client.get_base(_doc_id) {
                return self.adopt_base_table(table);
            }
        }
        #[cfg(all(target_arch = "wasm32", feature = "wasm-http"))]
        if let Some(bridge) = &self.wasm_http {
            bridge.refresh_base(_doc_id);
        }
        false
    }

    /// Sends changed fields of a record to the server, if there is one.
    pub(crate) fn send_base_patch(
        &mut self,
        doc_id: u64,
        record_id: u64,
        req: PatchBaseRecordRequest,
    ) {
        self.write_grid(GridWrite::PatchRecord {
            doc_id,
            record_id,
            req,
        });
    }

    /// An ID for a new worksheet or record next to those in `used`. With a server,
    /// it is replaced by a real one later.
    pub(crate) fn new_grid_id(&self, used: impl Iterator<Item = u64>) -> u64 {
        let highest = used.max().unwrap_or(0);
        if self.server_connected {
            highest.max(LOCAL_IDS) + 1
        } else {
            highest + 1
        }
    }

    pub(crate) fn new_record_id(&self) -> u64 {
        let records = self
            .base_records(self.active_base_doc_id)
            .unwrap_or_default();
        self.new_grid_id(records.iter().map(|r| r.id))
    }

    fn base_records(&self, doc_id: u64) -> Option<Vec<BaseRecord>> {
        let table = self.snapshot.bases.iter().find(|b| b.doc_id == doc_id)?;
        Some(table.records.clone())
    }

    pub fn push_base_undo(&mut self) {
        let doc_id = self.active_base_doc_id;
        let Some(before) = self.base_records(doc_id) else {
            return;
        };
        let top = self.base_undo_stack.last();
        if top.is_some_and(|s| s.doc_id == doc_id && s.after.is_none() && s.before == before) {
            return;
        }
        let step = BaseUndo {
            doc_id,
            before,
            after: None,
        };
        push_capped(&mut self.base_undo_stack, step);
        self.base_redo_stack.clear();
    }

    /// Call when an inline edit ends, with the final content of the field.
    pub(crate) fn finish_base_undo(&mut self, record_id: u64, field: &str, value: &str) {
        let doc_id = self.active_base_doc_id;
        let now = self.base_records(doc_id);
        let Some(i) = self
            .base_undo_stack
            .iter()
            .rposition(|s| s.doc_id == doc_id)
        else {
            return;
        };
        let step = &mut self.base_undo_stack[i];
        if let Some(after) = &mut step.after {
            if let Some(rec) = after.iter_mut().find(|r| r.id == record_id) {
                set_base_field(rec, field, value);
            }
        } else if now.as_ref() == Some(&step.before) {
            self.base_undo_stack.remove(i);
        }
    }

    pub fn base_undo(&mut self) {
        while let Some(step) = pop_for(&mut self.base_undo_stack, self.active_base_doc_id) {
            if let Some(redo) = self.revert_base_step(step) {
                push_capped(&mut self.base_redo_stack, redo);
                return;
            }
        }
    }

    pub fn base_redo(&mut self) {
        while let Some(step) = pop_for(&mut self.base_redo_stack, self.active_base_doc_id) {
            if let Some(undo) = self.revert_base_step(step) {
                push_capped(&mut self.base_undo_stack, undo);
                return;
            }
        }
    }

    /// Reverts one step and tells the server. Returns the opposite step, or nothing
    /// if there was nothing left to revert.
    fn revert_base_step(&mut self, step: BaseUndo) -> Option<BaseUndo> {
        let doc_id = step.doc_id;
        let now = self.base_records(doc_id)?;
        let after = step.after.unwrap_or_else(|| now.clone());
        let next = revert_records(&step.before, &after, &now);
        self.base_edit_cell = None;
        if next == now {
            return None;
        }
        if let Some(table) = self.snapshot.bases.iter_mut().find(|b| b.doc_id == doc_id) {
            table.records.clone_from(&next);
            table.revision += 1;
        }
        self.send_base_changes(doc_id, &now, &next);
        Some(BaseUndo {
            doc_id,
            before: now,
            after: Some(next),
        })
    }

    fn send_base_changes(&mut self, doc_id: u64, from: &[BaseRecord], to: &[BaseRecord]) {
        if !self.server_connected {
            return;
        }
        for rec in to {
            let Some(old) = from.iter().find(|r| r.id == rec.id) else {
                self.send_new_base_record(doc_id, rec);
                continue;
            };
            let state = |r: &BaseRecord| (r.status, r.progress, r.done);
            let moved = state(old) != state(rec);
            let retitled = old.title != rec.title;
            if moved || retitled {
                let req = PatchBaseRecordRequest {
                    status: moved.then_some(rec.status),
                    progress: moved.then_some(rec.progress),
                    done: moved.then_some(rec.done),
                    title: retitled.then(|| rec.title.clone()),
                };
                self.send_base_patch(doc_id, rec.id, req);
            }
        }
        for old in from.iter().filter(|o| to.iter().all(|r| r.id != o.id)) {
            self.write_grid(GridWrite::DeleteRecord {
                doc_id,
                record_id: old.id,
            });
        }
    }

    /// Sends a record that was added locally. Returns its ID from now on.
    pub(crate) fn share_new_base_record(&mut self, record_id: u64) -> u64 {
        let doc_id = self.active_base_doc_id;
        let records = self.base_records(doc_id).unwrap_or_default();
        let Some(index) = records.iter().position(|r| r.id == record_id) else {
            return record_id;
        };
        self.send_new_base_record(doc_id, &records[index]);
        match self.grid_outbox.last_renamed {
            Some((from, to)) if from == record_id => to,
            _ => record_id,
        }
    }

    fn send_new_base_record(&mut self, doc_id: u64, rec: &BaseRecord) {
        let req = CreateBaseRecordRequest {
            title: rec.title.clone(),
            owner: rec.owner.clone(),
            status: rec.status,
            priority: rec.priority.clone(),
            progress: rec.progress,
            due_date: rec.due_date.clone(),
            module_tag: rec.module_tag.clone(),
        };
        let local_id = rec.id;
        self.write_grid(GridWrite::AddRecord {
            doc_id,
            local_id,
            req,
        });
    }

    /// Sends what is waiting and loads what may have been missed before `channel`
    /// was connected.
    pub(crate) fn on_channel_live(&mut self, channel: &str, cx: &mut Context<Self>) {
        self.resume_grid();
        let Some((kind, id)) = channel.split_once(':') else {
            return;
        };
        let Ok(doc_id) = id.parse::<u64>() else {
            return;
        };
        match kind {
            "sheet" => {
                self.refresh_sheet(doc_id);
                self.refresh_formula_input(cx);
            }
            "base" => {
                self.refresh_base(doc_id);
            }
            _ => {}
        }
    }
}

/// Removes the latest step made in `doc_id`.
fn pop_for(stack: &mut Vec<BaseUndo>, doc_id: u64) -> Option<BaseUndo> {
    let i = stack.iter().rposition(|s| s.doc_id == doc_id)?;
    let step = stack.remove(i);
    // The step before this one led to where this one started.
    if let Some(previous) = stack.iter_mut().rev().find(|s| s.doc_id == doc_id) {
        previous.after.get_or_insert_with(|| step.before.clone());
    }
    Some(step)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn record(id: u64, title: &str, status: BaseStatus) -> BaseRecord {
        BaseRecord {
            id,
            title: title.into(),
            owner: "Kay".into(),
            status,
            priority: "P1".into(),
            estimate_days: 2,
            progress: 0,
            due_date: String::new(),
            done: false,
            module_tag: String::new(),
        }
    }

    #[test]
    fn undo_reverts_only_the_own_step() {
        let todo = BaseStatus::Todo;
        let before = [
            record(1, "a", todo),
            record(2, "b", todo),
            record(3, "c", todo),
        ];
        // This user renamed 1, deleted 2 and added 4.
        let after = [
            record(1, "mine", todo),
            record(3, "c", todo),
            record(4, "new", todo),
        ];
        // Others then moved 1, renamed 3 and added 5.
        let now = [
            record(1, "mine", BaseStatus::Review),
            record(3, "theirs", todo),
            record(4, "new", todo),
            record(5, "other", todo),
        ];
        let result = revert_records(&before, &after, &now);
        let expected = [
            record(1, "a", BaseStatus::Review),
            record(2, "b", todo),
            record(3, "theirs", todo),
            record(5, "other", todo),
        ];
        assert_eq!(result, expected);
        // And redo brings the step back.
        assert_eq!(revert_records(&now, &expected, &expected)[0].title, "mine");
    }

    #[test]
    fn a_field_somebody_changed_since_is_left_alone() {
        let todo = BaseStatus::Todo;
        let result = revert_records(
            &[record(1, "a", todo)],
            &[record(1, "mine", todo)],
            &[record(1, "theirs", todo)],
        );
        assert_eq!(result[0].title, "theirs");
    }
}
