//! Cell-level merge of the `tableData` JSON grid.

use openlark_ooxml::markdown::{markdown_table_rows, MdBlock};

use super::align::align_blocks;
use super::merge_aligned;
use super::text::{merge_text, RichText};

type Grid = Vec<Vec<String>>;
/// Index of one row or column in each input.
type Line = (Option<usize>, Option<usize>, Option<usize>);

/// Never typed by users, so it can separate the cells of a line.
const CELL: &str = "\u{1f}";

fn columns(grid: &Grid) -> Grid {
    (0..grid[0].len())
        .map(|c| grid.iter().map(|r| r[c].clone()).collect())
        .collect()
}

/// Merges the order of rows (or of columns) of the three grids.
fn merge_lines(base: &Grid, ours: &Grid, theirs: &Grid) -> Vec<Line> {
    let blocks = |g: &Grid| -> Vec<MdBlock> {
        g.iter()
            .map(|l| MdBlock::plain("line", l.join(CELL)))
            .collect()
    };
    let (b, o, t) = (blocks(base), blocks(ours), blocks(theirs));
    merge_aligned(
        &b,
        &o,
        &t,
        &align_blocks(&b, &o, true),
        &align_blocks(&b, &t, true),
    )
    .iter()
    .map(|m| (m.base, m.ours, m.theirs))
    .collect()
}

/// Replays our cell, row and column changes since `base` on top of `theirs`.
/// Returns `None` when one of the inputs is not a valid grid.
pub fn merge_tables(base: &str, ours: &str, theirs: &str) -> Option<String> {
    let parse = |json: &str| markdown_table_rows(Some(json).filter(|s| !s.is_empty()));
    let (base, ours, theirs) = (parse(base)?, parse(ours)?, parse(theirs)?);
    let rows = merge_lines(&base, &ours, &theirs);
    let width = base[0].len();
    let cols: Vec<Line> = if ours[0].len() == width && theirs[0].len() == width {
        (0..width).map(|c| (Some(c), Some(c), Some(c))).collect()
    } else {
        merge_lines(&columns(&base), &columns(&ours), &columns(&theirs))
    };
    let cell = |g: &Grid, r: Option<usize>, c: Option<usize>| Some(g[r?][c?].clone());
    let grid: Grid = rows
        .iter()
        .map(|&(rb, ro, rt)| {
            cols.iter()
                .map(|&(cb, co, ct)| {
                    let o = cell(&ours, ro, co);
                    let t = cell(&theirs, rt, ct);
                    match (cell(&base, rb, cb), o, t) {
                        (Some(b), Some(o), Some(t)) => {
                            let rich = |s: String| RichText::of(&MdBlock::plain("cell", s));
                            merge_text(&rich(b), &rich(o), &rich(t))
                                .iter()
                                .map(|c| c.ch)
                                .collect()
                        }
                        (_, o, t) => o.filter(|s| !s.is_empty()).or(t).unwrap_or_default(),
                    }
                })
                .collect()
        })
        .collect();
    if grid.first().is_none_or(Vec::is_empty) {
        return None;
    }
    serde_json::to_string(&grid).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rows_columns_and_cells_combine() {
        let base = r#"[["a","b"],["1","2"]]"#;
        assert_eq!(
            merge_tables(
                base,
                r#"[["a","b"],["1","2"],["3","4"]]"#,
                r#"[["a","B"],["1","2"]]"#
            )
            .unwrap(),
            r#"[["a","B"],["1","2"],["3","4"]]"#
        );
        assert_eq!(
            merge_tables(
                base,
                r#"[["a","b","c"],["1","2",""]]"#,
                r#"[["a","b"],["1","22"]]"#
            )
            .unwrap(),
            r#"[["a","b","c"],["1","22",""]]"#
        );
        assert!(merge_tables("nope", base, base).is_none());
    }
}
