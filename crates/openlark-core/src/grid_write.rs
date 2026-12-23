//! Changes to spreadsheets and bases on their way to the server.
//!
//! Such changes are plain requests without a history on the server. The client keeps
//! them in order until they are answered, and shows them on top of whatever version
//! arrives in the meantime.

use crate::formula::recalculate_worksheet;
use crate::model::*;

/// IDs from here on are made up by a client and wait for one from the server.
pub const LOCAL_IDS: u64 = 1_000_000_000;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GridWrite {
    Cells {
        doc_id: u64,
        req: SheetCellsPatchRequest,
    },
    AddWorksheet {
        doc_id: u64,
        local_id: u64,
        title: String,
    },
    AddRecord {
        doc_id: u64,
        local_id: u64,
        req: CreateBaseRecordRequest,
    },
    PatchRecord {
        doc_id: u64,
        record_id: u64,
        req: PatchBaseRecordRequest,
    },
    DeleteRecord {
        doc_id: u64,
        record_id: u64,
    },
}

/// The answer to a [`GridWrite`]: the document after the change.
#[derive(Debug, Clone, PartialEq)]
pub enum GridState {
    Sheet(SheetWorkbook),
    Base(BaseTable),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GridWriteError {
    /// Trying again is pointless.
    Rejected(String),
    /// The server cannot be reached or does not answer properly right now.
    Unavailable(String),
}

impl GridWriteError {
    /// `status` is the HTTP status, if there was an answer.
    pub fn new(status: Option<u16>, message: String) -> Self {
        match status {
            Some(401 | 408 | 429) => GridWriteError::Unavailable(message),
            Some(400..=499) => GridWriteError::Rejected(message),
            _ => GridWriteError::Unavailable(message),
        }
    }
}

impl GridWrite {
    pub fn doc_id(&self) -> u64 {
        match self {
            GridWrite::Cells { doc_id, .. }
            | GridWrite::AddWorksheet { doc_id, .. }
            | GridWrite::AddRecord { doc_id, .. }
            | GridWrite::PatchRecord { doc_id, .. }
            | GridWrite::DeleteRecord { doc_id, .. } => *doc_id,
        }
    }

    pub fn is_sheet(&self) -> bool {
        matches!(
            self,
            GridWrite::Cells { .. } | GridWrite::AddWorksheet { .. }
        )
    }

    /// The made-up ID and the real one, given the answer to this write.
    pub fn assigned_id(&self, answer: &GridState) -> Option<(u64, u64)> {
        // The server appends, and answers with the state right after that.
        match (self, answer) {
            (GridWrite::AddWorksheet { local_id, .. }, GridState::Sheet(book)) => {
                Some((*local_id, book.sheets.last()?.id))
            }
            (GridWrite::AddRecord { local_id, .. }, GridState::Base(table)) => {
                Some((*local_id, table.records.last()?.id))
            }
            _ => None,
        }
    }

    /// Replaces the ID of a worksheet or record.
    pub fn rename(&mut self, from: u64, to: u64) {
        let id = match self {
            GridWrite::Cells { req, .. } => &mut req.sheet_id,
            GridWrite::AddWorksheet { local_id, .. } | GridWrite::AddRecord { local_id, .. } => {
                local_id
            }
            GridWrite::PatchRecord { record_id, .. }
            | GridWrite::DeleteRecord { record_id, .. } => record_id,
        };
        if *id == from {
            *id = to;
        }
    }

    /// Repeats this change on a version of the workbook without it. `local` is the
    /// version on screen, which has it.
    pub fn apply_to_workbook(&self, book: &mut SheetWorkbook, local: &SheetWorkbook) {
        match self {
            GridWrite::Cells { req, .. } => {
                let Some(ws) = book.sheets.iter_mut().find(|ws| ws.id == req.sheet_id) else {
                    return;
                };
                for cell in &req.cells {
                    if let Some((row, col)) = parse_a1(&cell.a1) {
                        ws.rows = ws.rows.max(row + 1);
                        ws.cols = ws.cols.max(col + 1);
                        ws.set_cell_raw(row, col, &cell.raw);
                    }
                }
                recalculate_worksheet(ws);
            }
            GridWrite::AddWorksheet { local_id, .. } => {
                let known = book.sheets.iter().any(|ws| ws.id == *local_id);
                let added = local.sheets.iter().find(|ws| ws.id == *local_id);
                book.sheets.extend(added.filter(|_| !known).cloned());
            }
            _ => {}
        }
    }

    /// Like [`Self::apply_to_workbook`], for a base.
    pub fn apply_to_table(&self, table: &mut BaseTable, local: &BaseTable) {
        match self {
            GridWrite::AddRecord { local_id, .. } => {
                let known = table.records.iter().any(|r| r.id == *local_id);
                let added = local.records.iter().find(|r| r.id == *local_id);
                table.records.extend(added.filter(|_| !known).cloned());
            }
            GridWrite::PatchRecord { record_id, req, .. } => {
                if let Some(rec) = table.records.iter_mut().find(|r| r.id == *record_id) {
                    rec.status = req.status.unwrap_or(rec.status);
                    rec.progress = req.progress.unwrap_or(rec.progress);
                    rec.done = req.done.unwrap_or(rec.done);
                    if let Some(title) = &req.title {
                        rec.title.clone_from(title);
                    }
                }
            }
            GridWrite::DeleteRecord { record_id, .. } => {
                table.records.retain(|r| r.id != *record_id);
            }
            _ => {}
        }
    }
}
