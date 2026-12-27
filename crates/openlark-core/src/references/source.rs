use super::{Error, Reading, Source};
use crate::model::*;
use serde::{Deserialize, Serialize};

pub(crate) const MAX_CELLS: usize = 512;
pub(crate) const MAX_READING_BYTES: usize = 96 * 1024;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Range {
    pub top: usize,
    pub left: usize,
    pub bottom: usize,
    pub right: usize,
}

fn address(s: &str) -> Result<(usize, usize), Error> {
    let s = s.trim();
    let letters = s.bytes().take_while(u8::is_ascii_alphabetic).count();
    if letters == 0 || letters > 3 || s.len() > 10 {
        return Err(Error::Range);
    }
    let pair = parse_a1(s).ok_or(Error::Range)?;
    if pair.0 >= 1_048_576 || pair.1 >= 16_384 {
        return Err(Error::Range);
    }
    Ok(pair)
}

impl Range {
    pub fn parse(a1: &str) -> Result<Self, Error> {
        let (a, b) = a1.split_once(':').unwrap_or((a1, a1));
        let (r, c) = address(a)?;
        let (s, d) = address(b)?;
        let range = Self {
            top: r.min(s),
            bottom: r.max(s),
            left: c.min(d),
            right: c.max(d),
        };
        range.check()?;
        Ok(range)
    }

    pub fn cell(row: usize, col: usize) -> Self {
        Self {
            top: row,
            left: col,
            bottom: row,
            right: col,
        }
    }

    pub fn a1(&self) -> String {
        if self.check().is_err() {
            return "?".into();
        }
        let first = format!("{}{}", col_index_to_letters(self.left), self.top + 1);
        if self.top == self.bottom && self.left == self.right {
            first
        } else {
            format!(
                "{first}:{}{}",
                col_index_to_letters(self.right),
                self.bottom + 1
            )
        }
    }

    pub(crate) fn check(&self) -> Result<(), Error> {
        if self.bottom >= 1_048_576
            || self.right >= 16_384
            || self.bottom < self.top
            || self.right < self.left
            || (self.bottom - self.top + 1) * (self.right - self.left + 1) > MAX_CELLS
        {
            return Err(Error::Range);
        }
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Field {
    Title,
    Owner,
    Status,
    Priority,
    Estimate,
    Progress,
    Due,
    Module,
}

impl Field {
    pub const ALL: [Self; 8] = [
        Self::Title,
        Self::Owner,
        Self::Status,
        Self::Priority,
        Self::Estimate,
        Self::Progress,
        Self::Due,
        Self::Module,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Self::Title => "title",
            Self::Owner => "owner",
            Self::Status => "status",
            Self::Priority => "priority",
            Self::Estimate => "estimate_days",
            Self::Progress => "progress",
            Self::Due => "due_date",
            Self::Module => "module_tag",
        }
    }

    pub fn from_name(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|f| f.name() == name)
    }

    pub fn value(self, rec: &BaseRecord) -> String {
        match self {
            Self::Title => rec.title.clone(),
            Self::Owner => rec.owner.clone(),
            Self::Status => rec.status.label().to_owned(),
            Self::Priority => rec.priority.clone(),
            Self::Estimate => rec.estimate_days.to_string(),
            Self::Progress => format!("{}%", rec.progress),
            Self::Due => rec.due_date.clone(),
            Self::Module => rec.module_tag.clone(),
        }
    }
}

impl Source {
    pub fn id(&self) -> u64 {
        match self {
            Self::Cells { doc, .. } | Self::Record { doc, .. } | Self::Filter { doc, .. } => *doc,
        }
    }

    pub(crate) fn remap(&mut self, id: u64) {
        match self {
            Self::Cells { doc, .. } | Self::Record { doc, .. } | Self::Filter { doc, .. } => {
                *doc = id
            }
        }
    }

    pub fn includes_record(&self, id: u64) -> bool {
        matches!(self,Self::Record{record,..} if *record==id)
    }
}

// Resolve document access before retrieving titles, selectors, values or revision
// history. Hosted snapshots are single-owner. A link never inherits target access.
pub(crate) fn authorize(ws: &WorkspaceSnapshot, id: u64) -> Result<&DocMeta, Error> {
    let mut candidates = ws.docs.iter().filter(|d| d.id == id);
    let d = candidates.next().ok_or(Error::Unavailable)?;
    if candidates.next().is_some() || d.trashed {
        return Err(Error::Unavailable);
    }
    let mut spaces = ws.workspaces.iter().filter(|w| w.id == d.workspace_id);
    let space = spaces.next().ok_or(Error::Access)?;
    if spaces.next().is_some() || space.owner_id != ws.user.id {
        return Err(Error::Access);
    }
    Ok(d)
}

pub fn can_link(ws: &WorkspaceSnapshot, id: u64) -> bool {
    authorize(ws, id).is_ok()
}

fn push(row: &mut Vec<String>, value: &str, budget: &mut usize) -> Result<(), Error> {
    *budget = budget.checked_sub(value.len()).ok_or(Error::Range)?;
    row.push(value.into());
    Ok(())
}

/// No selectors are parsed as formulas, HTML, or scripts. A filtered source
/// resolves the current matching records, not a captured array of row offsets.
pub fn table(ws: &WorkspaceSnapshot, source: &Source) -> Result<Reading, Error> {
    let mut budget = MAX_READING_BYTES;
    let meta = authorize(ws, source.id())?;
    match source {
        Source::Cells { doc, tab, range } if meta.kind == "sheet" => {
            range.check()?;
            let wb = ws
                .sheets
                .iter()
                .find(|s| s.doc_id == *doc)
                .ok_or(Error::Unavailable)?;
            let (index, sheet) = wb
                .sheets
                .iter()
                .enumerate()
                .find(|(_, s)| s.id == *tab)
                .ok_or(Error::Unavailable)?;
            let mut rows = vec![
                vec![String::new(); range.right - range.left + 1];
                range.bottom - range.top + 1
            ];
            let mut seen = std::collections::BTreeSet::new();
            for cell in &sheet.cells {
                if !(range.top..=range.bottom).contains(&cell.row)
                    || !(range.left..=range.right).contains(&cell.col)
                {
                    continue;
                }
                if !seen.insert((cell.row, cell.col)) {
                    return Err(Error::Unavailable);
                }
                let value = crate::formats::display_value(ws, *doc, cell);
                budget = budget.checked_sub(value.len()).ok_or(Error::Range)?;
                rows[cell.row - range.top][cell.col - range.left] = value.to_owned();
            }
            if seen.is_empty() && (range.bottom >= sheet.rows || range.right >= sheet.cols) {
                return Err(Error::Unavailable);
            }
            Ok(Reading {
                rows,
                locator: format!("cell:{index}:{}:{}", range.top, range.left),
                revision: wb.revision,
            })
        }
        Source::Record { doc, record, field } if meta.kind == "base" => {
            let base = ws
                .bases
                .iter()
                .find(|s| s.doc_id == *doc)
                .ok_or(Error::Unavailable)?;
            let rec = base
                .records
                .iter()
                .find(|r| r.id == *record)
                .ok_or(Error::Unavailable)?;
            let mut row = vec![];
            push(&mut row, &field.value(rec), &mut budget)?;
            Ok(Reading {
                rows: vec![row],
                locator: format!("record:{record}"),
                revision: base.revision,
            })
        }
        Source::Filter { doc, status, field } if meta.kind == "base" => {
            let base = ws
                .bases
                .iter()
                .find(|s| s.doc_id == *doc)
                .ok_or(Error::Unavailable)?;
            let mut rows = Vec::new();
            let mut locator = String::new();
            for rec in base
                .records
                .iter()
                .filter(|r| status.is_none_or(|s| r.status == s))
            {
                if rows.len() >= MAX_CELLS / 2 {
                    return Err(Error::Range);
                }
                if rows.is_empty() {
                    locator = format!("record:{}", rec.id)
                }
                let mut row = vec![];
                push(&mut row, &rec.title, &mut budget)?;
                push(&mut row, &field.value(rec), &mut budget)?;
                rows.push(row);
            }
            Ok(Reading {
                rows,
                locator,
                revision: base.revision,
            })
        }
        _ => Err(Error::Unavailable),
    }
}
