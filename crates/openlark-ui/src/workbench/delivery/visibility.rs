//! Transient editor filters are local and are never copied to the server.
//! Check them again at confirmation, not just when constructing the picker.
use super::{App, Publication};
use crate::views::sheet_extras::SheetExtrasState;
use openlark_core::{model::parse_a1, SheetWorkbook};

fn shown(book: &SheetWorkbook, extras: &SheetExtrasState, locator: &str) -> bool {
    let Some((tab, address)) = locator.split_once(" · ") else {
        return false;
    };
    let Some(index) = tab
        .strip_prefix('S')
        .and_then(|s| s.parse::<usize>().ok())
        .and_then(|i| i.checked_sub(1))
    else {
        return false;
    };
    let Some(sheet) = book.sheets.get(index) else {
        return false;
    };
    let Some((row, col)) = parse_a1(address) else {
        return false;
    };
    if extras
        .col_groups
        .iter()
        .any(|g| g.collapsed && col > g.start && col <= g.end)
        || extras
            .row_groups
            .iter()
            .any(|g| g.collapsed && row > g.start && row <= g.end)
    {
        return false;
    }
    if row == 0 {
        return true;
    }
    !extras.hidden_values_by_col.iter().any(|(c, values)| {
        !values.is_empty()
            && values.contains(
                sheet
                    .get_cell(row, *c)
                    .map(|v| v.computed.trim())
                    .unwrap_or(""),
            )
    })
}

pub(super) fn allowed(v: &App, doc: u64, label: &str) -> bool {
    if doc != v.active_sheet_doc_id {
        return true;
    }
    v.snapshot
        .sheets
        .iter()
        .find(|s| s.doc_id == doc)
        .is_some_and(|book| shown(book, &v.sheet_extras, label))
}
pub(super) fn screened(v: &App, copy: &Publication) -> bool {
    copy.materials
        .iter()
        .all(|m| m.kind != "sheet" || m.fields.iter().all(|f| allowed(v, m.doc, &f.label)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::views::sheet_extras::CollapseGroup;
    use openlark_core::{SheetCell, Worksheet};

    #[test]
    fn cells_excluded_by_local_visibility_are_not_selectable() {
        let sheet = Worksheet {
            id: 1,
            title: "tab".into(),
            rows: 10,
            cols: 5,
            cells: vec![SheetCell {
                a1: "A2".into(),
                row: 1,
                col: 0,
                computed: "excluded".into(),
                raw: "excluded".into(),
            }],
        };
        let book = SheetWorkbook {
            doc_id: 1,
            title: "sheet".into(),
            revision: 0,
            sheets: vec![sheet],
        };
        let mut filter = SheetExtrasState::default();
        filter.col_groups.push(CollapseGroup {
            start: 0,
            end: 2,
            collapsed: true,
        });
        filter.row_groups.push(CollapseGroup {
            start: 3,
            end: 7,
            collapsed: true,
        });
        filter
            .hidden_values_by_col
            .entry(0)
            .or_default()
            .insert("excluded".into());
        assert!(shown(&book, &filter, "S1 · A1"));
        for blocked in ["S1 · B1", "S1 · D2", "S1 · A6", "S2 · A1", "private"] {
            assert!(!shown(&book, &filter, blocked), "{blocked}");
        }
    }
}
