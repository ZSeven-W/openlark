//! Sends changes of spreadsheets and bases to the server: one at a time, in order,
//! and again after an interruption.

use std::collections::VecDeque;

use openlark_core::grid_write::{GridState, GridWrite, GridWriteError};

use crate::app_view::OpenLarkAppView;

#[derive(Debug, Default)]
pub(crate) struct GridOutbox {
    /// Changes without an answer, oldest first.
    writes: VecDeque<GridWrite>,
    /// The first one is on its way.
    #[cfg_attr(not(target_arch = "wasm32"), allow(dead_code))]
    in_flight: bool,
    /// The last attempt did not reach the server.
    offline: bool,
    /// The last ID the server replaced, and the new one.
    pub(crate) last_renamed: Option<(u64, u64)>,
    /// Messages for the user about changes the server refused.
    pub(crate) rejected: Vec<String>,
}

impl GridOutbox {
    /// Unanswered changes of a document.
    pub(crate) fn pending(&self, doc_id: u64) -> impl Iterator<Item = &GridWrite> {
        self.writes.iter().filter(move |w| w.doc_id() == doc_id)
    }
}

#[cfg_attr(
    not(any(feature = "native-http", feature = "wasm-http")),
    allow(dead_code)
)]
impl OpenLarkAppView {
    /// Sends a change that is on screen already.
    pub(crate) fn write_grid(&mut self, write: GridWrite) {
        if self.server_connected {
            self.grid_outbox.writes.push_back(write);
            self.flush_grid();
        }
    }

    /// The server is there again.
    pub(crate) fn resume_grid(&mut self) {
        if std::mem::take(&mut self.grid_outbox.offline) {
            self.flush_grid();
        }
    }

    #[cfg(all(not(target_arch = "wasm32"), feature = "native-http"))]
    fn flush_grid(&mut self) {
        if self.grid_outbox.offline || self.grid_outbox.writes.is_empty() {
            return;
        }
        let Ok(client) = openlark_core::client::OpenLarkHttpClient::new(&self.server_url) else {
            return;
        };
        while let Some(write) = self.grid_outbox.writes.front().cloned() {
            let result = client.send_grid_write(&write);
            if !self.on_grid_write(&write, result) {
                break;
            }
        }
    }

    #[cfg(all(target_arch = "wasm32", feature = "wasm-http"))]
    fn flush_grid(&mut self) {
        let outbox = &mut self.grid_outbox;
        if outbox.offline || outbox.in_flight {
            return;
        }
        if let (Some(bridge), Some(write)) = (&self.wasm_http, outbox.writes.front()) {
            outbox.in_flight = true;
            bridge.send_grid_write(write.clone());
        }
    }

    #[cfg(not(any(
        all(not(target_arch = "wasm32"), feature = "native-http"),
        all(target_arch = "wasm32", feature = "wasm-http")
    )))]
    fn flush_grid(&mut self) {}

    /// Handles the answer to the oldest change, then sends the next one.
    #[cfg(all(target_arch = "wasm32", feature = "wasm-http"))]
    pub(crate) fn on_grid_answer(
        &mut self,
        write: &GridWrite,
        result: Result<GridState, GridWriteError>,
    ) {
        self.grid_outbox.in_flight = false;
        if self.grid_outbox.writes.front() != Some(write) {
            // Belongs to a server this view is no longer connected to.
            self.flush_grid();
        } else if self.on_grid_write(write, result) {
            self.flush_grid();
        }
    }

    /// Returns whether to go on with the next change.
    fn on_grid_write(
        &mut self,
        write: &GridWrite,
        result: Result<GridState, GridWriteError>,
    ) -> bool {
        match result {
            Ok(answer) => {
                self.grid_outbox.writes.pop_front();
                if let Some((from, to)) = write.assigned_id(&answer) {
                    self.grid_outbox.last_renamed = Some((from, to));
                    for later in &mut self.grid_outbox.writes {
                        if later.doc_id() == write.doc_id() {
                            later.rename(from, to);
                        }
                    }
                    if write.is_sheet() {
                        self.rename_worksheet(write.doc_id(), from, to);
                    } else {
                        self.rename_base_record(write.doc_id(), from, to);
                    }
                }
                match answer {
                    GridState::Sheet(book) => self.adopt_workbook(book),
                    GridState::Base(table) => self.adopt_base_table(table),
                };
                true
            }
            Err(GridWriteError::Unavailable(_)) => {
                self.grid_outbox.offline = true;
                false
            }
            Err(GridWriteError::Rejected(message)) => {
                self.grid_outbox.writes.pop_front();
                self.grid_outbox.rejected.push(message);
                // Show what is really there.
                if write.is_sheet() {
                    self.refresh_sheet(write.doc_id());
                } else {
                    self.refresh_base(write.doc_id());
                }
                true
            }
        }
    }

    /// The server gave a worksheet another ID than this view.
    fn rename_worksheet(&mut self, doc_id: u64, from: u64, to: u64) {
        let steps = self
            .sheet_undo_stack
            .iter_mut()
            .chain(&mut self.sheet_redo_stack);
        for step in steps.filter(|s| s.doc_id == doc_id && s.sheet_id == from) {
            step.sheet_id = to;
        }
        if let Some(book) = self.snapshot.sheets.iter_mut().find(|s| s.doc_id == doc_id) {
            for ws in book.sheets.iter_mut().filter(|ws| ws.id == from) {
                ws.id = to;
            }
        }
    }

    /// The server gave a record another ID than this view.
    fn rename_base_record(&mut self, doc_id: u64, from: u64, to: u64) {
        let steps = self
            .base_undo_stack
            .iter_mut()
            .chain(&mut self.base_redo_stack);
        for step in steps.filter(|s| s.doc_id == doc_id) {
            for rec in step
                .before
                .iter_mut()
                .chain(step.after.iter_mut().flatten())
            {
                if rec.id == from {
                    rec.id = to;
                }
            }
        }
        if let Some(table) = self.snapshot.bases.iter_mut().find(|b| b.doc_id == doc_id) {
            for rec in table.records.iter_mut().filter(|r| r.id == from) {
                rec.id = to;
            }
        }
        let extras = &mut self.base_extras;
        let rename = |id: &mut u64| {
            if *id == from {
                *id = to;
            }
        };
        self.base_edit_cell
            .iter_mut()
            .for_each(|(id, _)| rename(id));
        extras.inspected_record_id.iter_mut().for_each(rename);
        extras
            .form
            .last_submitted_record_id
            .iter_mut()
            .for_each(rename);
        extras.hierarchy_parents = std::mem::take(&mut extras.hierarchy_parents)
            .into_iter()
            .map(|(mut child, mut parent)| {
                rename(&mut child);
                rename(&mut parent);
                (child, parent)
            })
            .collect();
        if let Some(offset) = extras.gantt_start_offsets.remove(&from) {
            extras.gantt_start_offsets.insert(to, offset);
        }
        for (a, b) in &mut extras.gantt_dependencies {
            rename(a);
            rename(b);
        }
    }
}
