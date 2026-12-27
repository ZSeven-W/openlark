use super::*;
use crate::formula::recalculate_worksheet;
use crate::model::col_index_to_letters;
use regex::Regex;
use std::sync::OnceLock;

/// Shift ordinary A1 / $A$1 references, including ranges and quoted tab names.
/// Reject edits that cannot be represented safely instead of changing strings,
/// structured references or references to other workbooks.
fn shift(raw: &str, at: usize, tab: &str, local: bool) -> Result<String, Error> {
    if !raw.starts_with('=') {
        return Ok(raw.to_owned());
    }
    static TOKENS: OnceLock<Regex> = OnceLock::new();
    let re=TOKENS.get_or_init(||Regex::new(
        r#"(?i)"(?:""|[^"])*"|(?:(?P<sheet>'(?:''|[^'])+'|[\pL_][\pL\d_.]*)!)?(?P<col>\$?[A-Z]{1,3}\$?)(?P<row>[1-9][0-9]{0,6})|[\[\]"]"#
    ).expect("A1 token expression"));
    let mut result = String::new();
    let mut pos = 0;
    let mut prior = 0;
    let mut applies = local;
    for c in re.captures_iter(raw) {
        let token = c.get(0).ok_or(Error::Formula)?;
        let Some(row) = c.name("row") else {
            if token.as_str().len() == 1 {
                return Err(Error::Formula);
            }
            continue;
        };
        let input = &raw[prior..token.start()];
        let before = raw[..token.start()].chars().next_back();
        let after = raw[token.end()..].chars().next();
        let named = |s: char| s.is_alphanumeric() || matches!(s, '.' | '_');
        if before.is_some_and(named) || after.is_some_and(named) || after == Some('(') {
            continue;
        }
        applies = if let Some(label) = c.name("sheet") {
            label
                .as_str()
                .trim_matches('\'')
                .replace("''", "'")
                .eq_ignore_ascii_case(tab)
        } else if input.trim() == ":" {
            applies
        } else if before == Some('!') {
            return Err(Error::Formula);
        } else {
            local
        };
        prior = token.end();
        let index: usize = row.as_str().parse().map_err(|_| Error::Formula)?;
        if !applies || index <= at {
            continue;
        }
        if index >= 1_048_576 {
            return Err(Error::Formula);
        }
        result.push_str(&raw[pos..row.start()]);
        result.push_str(&(index + 1).to_string());
        pos = row.end();
    }
    result.push_str(&raw[pos..]);
    Ok(result)
}

/// Binding IDs and worksheet IDs stay fixed. Inserting above either endpoint
/// moves the corresponding anchor. Interior insertions expand the range.
/// Source coordinates and the workbook are committed as one snapshot edit.
pub fn insert_row(ws: &mut WorkspaceSnapshot, doc: u64, tab: u64, at: usize) -> Result<(), Error> {
    authorize(ws, doc)?;
    let mut idx = Registry::load(ws)?;
    let mut wb = ws
        .sheets
        .iter()
        .find(|b| b.doc_id == doc)
        .cloned()
        .ok_or(Error::Unavailable)?;
    let sheet = wb
        .sheets
        .iter()
        .find(|s| s.id == tab)
        .ok_or(Error::Unavailable)?;
    if at > sheet.rows || sheet.rows >= 1_048_576 {
        return Err(Error::Range);
    }
    let tab_name = sheet.title.clone();
    for sheet in &mut wb.sheets {
        let local = sheet.id == tab;
        let mut dirty = local;
        if local {
            sheet.rows += 1;
        }
        for cell in &mut sheet.cells {
            if local && cell.row >= at {
                if cell.row >= 1_048_575 {
                    return Err(Error::Range);
                }
                cell.row += 1;
                cell.a1 = format!("{}{}", col_index_to_letters(cell.col), cell.row + 1);
            }
            if cell.raw.starts_with('=') {
                let next = shift(&cell.raw, at, &tab_name, local)?;
                if next != cell.raw {
                    cell.raw = next;
                    dirty = true;
                }
            }
        }
        if dirty {
            recalculate_worksheet(sheet);
        }
    }
    wb.revision = wb.revision.saturating_add(1);
    for b in &mut idx.links {
        if let Source::Cells {
            doc: d,
            tab: t,
            range,
        } = &mut b.source
        {
            if *d != doc || *t != tab {
                continue;
            }
            range.check()?;
            if at <= range.top {
                range.top += 1
            }
            if at <= range.bottom {
                range.bottom += 1
            }
            range.check()?;
        }
    }
    let data = idx.encoded()?;
    let dest = ws
        .sheets
        .iter_mut()
        .find(|b| b.doc_id == doc)
        .ok_or(Error::Unavailable)?;
    *dest = wb;
    if !idx.links.is_empty() {
        ws.projects.insert(KEY.into(), data);
    }
    Ok(())
}

#[test]
fn shifts_refs_not_literals_or_function_names() {
    assert_eq!(
        shift(r#"=SUM($A$3:B9)+LOG10(C2)&"D4""#, 2, "A", true).unwrap(),
        r#"=SUM($A$4:B10)+LOG10(C2)&"D4""#
    );
    assert_eq!(
        shift("='May sales'!A3:A5+Other!A3+B3", 1, "May sales", false).unwrap(),
        "='May sales'!A4:A6+Other!A3+B3"
    );
}
