use std::path::Path;

use openlark_core::model::{col_index_to_letters, SheetCell, SheetWorkbook, SlideDeck, WhiteboardDoc, Worksheet};
use openlark_core::sdk::{BaseSdk, BoardSdk, DocumentSdk, PresentationSdk, WorkbookSdk};
use openlark_ooxml::board::FlowGraph;
use openlark_ooxml::csv::{format_tsv, parse_tsv};
use openlark_ooxml::markdown::MdBlock;
use serde_json::{json, Value};

use crate::cli::{BaseAction, BoardAction, DetailLevel, DocAction, SheetAction, SlidesAction};
use crate::error::{CliError, CliResult};

#[derive(Debug, Clone)]
pub enum CommandOutput {
    Json(Value),
    Raw(String),
}

fn ext_lower(path: &Path) -> String {
    path.extension()
        .and_then(|e| e.to_str())
        .map(|s| s.to_ascii_lowercase())
        .unwrap_or_default()
}

fn parse_ops_array(ops_json: &str) -> CliResult<Vec<Value>> {
    let val: Value = serde_json::from_str(ops_json)
        .map_err(|e| CliError::Message(format!("invalid --ops JSON: {e}")))?;
    val.as_array()
        .cloned()
        .ok_or_else(|| CliError::Message("--ops must be a JSON array".to_string()))
}

// ---------------------------------------------------------------------------
// Sheet (.xlsx, .csv, .tsv, .json)
// ---------------------------------------------------------------------------

fn load_workbook(path: &Path) -> CliResult<WorkbookSdk> {
    let ext = ext_lower(path);
    match ext.as_str() {
        "xlsx" => {
            let bytes = std::fs::read(path)?;
            Ok(WorkbookSdk::from_xlsx_bytes(&bytes)?)
        }
        "csv" => {
            let text = std::fs::read_to_string(path)?;
            Ok(WorkbookSdk::from_csv("Sheet1", &text)?)
        }
        "tsv" => {
            let text = std::fs::read_to_string(path)?;
            let rows = parse_tsv(&text);
            let mut cells = Vec::new();
            let mut max_cols = 1usize;
            for (r, row) in rows.iter().enumerate() {
                max_cols = max_cols.max(row.len());
                for (c, val) in row.iter().enumerate() {
                    if !val.is_empty() {
                        cells.push(SheetCell {
                            a1: format!("{}{}", col_index_to_letters(c), r + 1),
                            row: r,
                            col: c,
                            raw: val.clone(),
                            computed: String::new(),
                        });
                    }
                }
            }
            let wb = SheetWorkbook {
                doc_id: 1,
                title: "Sheet1".to_string(),
                revision: 1,
                sheets: vec![Worksheet {
                    id: 1,
                    title: "Sheet1".to_string(),
                    rows: rows.len().max(1),
                    cols: max_cols,
                    cells,
                }],
            };
            Ok(WorkbookSdk::from_workbook(wb))
        }
        "json" => {
            let text = std::fs::read_to_string(path)?;
            let wb: SheetWorkbook = serde_json::from_str(&text)?;
            Ok(WorkbookSdk::from_workbook(wb))
        }
        _ => {
            let bytes = std::fs::read(path)?;
            Ok(WorkbookSdk::from_xlsx_bytes(&bytes)?)
        }
    }
}

fn workbook_sheet_to_tsv(sdk: &WorkbookSdk, sheet_idx: usize) -> String {
    let Some(ws) = sdk.workbook.sheets.get(sheet_idx) else {
        return String::new();
    };
    let max_r = ws.cells.iter().map(|c| c.row + 1).max().unwrap_or(0);
    let max_c = ws.cells.iter().map(|c| c.col + 1).max().unwrap_or(0);
    let mut grid = vec![vec![String::new(); max_c]; max_r];
    for cell in &ws.cells {
        if cell.row < max_r && cell.col < max_c {
            grid[cell.row][cell.col] = if cell.computed.is_empty() {
                cell.raw.clone()
            } else {
                cell.computed.clone()
            };
        }
    }
    format_tsv(&grid)
}

fn save_workbook(path: &Path, sdk: &WorkbookSdk, sheet_filter: &str) -> CliResult<()> {
    let sheet_idx = if sheet_filter.trim().is_empty() {
        0
    } else {
        sdk.workbook
            .sheets
            .iter()
            .position(|s| s.title.eq_ignore_ascii_case(sheet_filter.trim()))
            .ok_or_else(|| CliError::Message(format!("sheet not found: {sheet_filter}")))?
    };

    match ext_lower(path).as_str() {
        "csv" => {
            std::fs::write(path, sdk.to_csv(sheet_idx))?;
        }
        "tsv" => {
            std::fs::write(path, workbook_sheet_to_tsv(sdk, sheet_idx))?;
        }
        "json" => {
            let json = serde_json::to_string_pretty(&sdk.workbook)?;
            std::fs::write(path, json)?;
        }
        _ => {
            let bytes = sdk.to_xlsx_bytes()?;
            std::fs::write(path, bytes)?;
        }
    }
    Ok(())
}

#[allow(clippy::too_many_arguments)]
pub fn run_sheet(
    action: SheetAction,
    file: &Path,
    detail: DetailLevel,
    sheet: &str,
    search: &str,
    formulas: bool,
    errors: bool,
    ops_json: &str,
    dry_run: bool,
    out: Option<&Path>,
) -> CliResult<CommandOutput> {
    let mut wb = load_workbook(file)?;
    match action {
        SheetAction::Inspect => Ok(CommandOutput::Json(wb.inspect(detail.as_str()))),
        SheetAction::Query => Ok(CommandOutput::Json(
            wb.query(sheet, search, formulas, errors, 200),
        )),
        SheetAction::Verify => Ok(CommandOutput::Json(wb.verify())),
        SheetAction::Patch => {
            let ops = parse_ops_array(ops_json)?;
            let (applied, diff) = wb.apply(&ops, dry_run)?;
            if !dry_run {
                let target = out.unwrap_or(file);
                save_workbook(target, &wb, sheet)?;
            }
            Ok(CommandOutput::Json(json!({
                "ok": true,
                "applied": applied,
                "dryRun": dry_run,
                "diff": diff,
            })))
        }
        SheetAction::Convert => {
            let target = out.ok_or_else(|| {
                CliError::Message("convert requires --out <path>".to_string())
            })?;
            save_workbook(target, &wb, sheet)?;
            Ok(CommandOutput::Json(json!({
                "ok": true,
                "in": file.display().to_string(),
                "out": target.display().to_string(),
                "sheetCount": wb.workbook.sheets.len(),
            })))
        }
    }
}

// ---------------------------------------------------------------------------
// Doc (.docx, .md, .html, .txt, .json)
// ---------------------------------------------------------------------------

fn load_doc(path: &Path) -> CliResult<DocumentSdk> {
    match ext_lower(path).as_str() {
        "docx" => {
            let bytes = std::fs::read(path)?;
            Ok(DocumentSdk::from_docx_bytes(&bytes)?)
        }
        "html" | "htm" => {
            let text = std::fs::read_to_string(path)?;
            Ok(DocumentSdk::from_html(&text)?)
        }
        "txt" => {
            let text = std::fs::read_to_string(path)?;
            let blocks: Vec<MdBlock> = text
                .split("\n\n")
                .map(str::trim)
                .filter(|p| !p.is_empty())
                .map(|p| MdBlock::plain("paragraph", p))
                .collect();
            Ok(DocumentSdk::from_blocks(1, &blocks)?)
        }
        "json" => {
            let text = std::fs::read_to_string(path)?;
            let val: Value = serde_json::from_str(&text)?;
            let blocks: Vec<MdBlock> = if val.is_array() {
                serde_json::from_value(val)?
            } else if let Some(arr) = val.get("blocks") {
                serde_json::from_value(arr.clone())?
            } else {
                return Err(CliError::Message(
                    "JSON doc must be an array of blocks or an object with a `blocks` array"
                        .to_string(),
                ));
            };
            Ok(DocumentSdk::from_blocks(1, &blocks)?)
        }
        _ => {
            let text = std::fs::read_to_string(path)?;
            Ok(DocumentSdk::from_markdown(&text)?)
        }
    }
}

fn save_doc(path: &Path, sdk: &mut DocumentSdk) -> CliResult<()> {
    match ext_lower(path).as_str() {
        "docx" => {
            let bytes = sdk.to_docx_bytes()?;
            std::fs::write(path, bytes)?;
        }
        "html" | "htm" => {
            std::fs::write(path, sdk.to_html())?;
        }
        "txt" => {
            let blocks = sdk.to_md_blocks();
            let plain = blocks
                .into_iter()
                .map(|b| b.text)
                .filter(|t| !t.trim().is_empty())
                .collect::<Vec<_>>()
                .join("\n\n");
            let out = if plain.is_empty() {
                String::new()
            } else {
                format!("{plain}\n")
            };
            std::fs::write(path, out)?;
        }
        "json" => {
            let outline = sdk.outline();
            let blocks = sdk.to_md_blocks();
            let json = serde_json::to_string_pretty(&json!({
                "outline": outline,
                "blocks": blocks,
            }))?;
            std::fs::write(path, json)?;
        }
        _ => {
            std::fs::write(path, sdk.to_markdown())?;
        }
    }
    Ok(())
}

#[allow(clippy::too_many_arguments)]
pub fn run_doc(
    action: DocAction,
    file: &Path,
    detail: DetailLevel,
    search: &str,
    block_type: &str,
    ops_json: &str,
    dry_run: bool,
    out: Option<&Path>,
) -> CliResult<CommandOutput> {
    let mut doc = load_doc(file)?;
    match action {
        DocAction::Inspect => Ok(CommandOutput::Json(doc.inspect(detail.as_str()))),
        DocAction::Query => Ok(CommandOutput::Json(doc.query(search, block_type))),
        DocAction::Verify => Ok(CommandOutput::Json(doc.verify())),
        DocAction::Patch => {
            let ops = parse_ops_array(ops_json)?;
            let (applied, diff) = doc.apply(&ops, dry_run)?;
            if !dry_run {
                let target = out.unwrap_or(file);
                save_doc(target, &mut doc)?;
            }
            Ok(CommandOutput::Json(json!({
                "ok": true,
                "applied": applied,
                "dryRun": dry_run,
                "diff": diff,
            })))
        }
        DocAction::Convert => {
            let target = out.ok_or_else(|| {
                CliError::Message("convert requires --out <path>".to_string())
            })?;
            save_doc(target, &mut doc)?;
            Ok(CommandOutput::Json(json!({
                "ok": true,
                "in": file.display().to_string(),
                "out": target.display().to_string(),
            })))
        }
    }
}

// ---------------------------------------------------------------------------
// Slides (.pptx, .json)
// ---------------------------------------------------------------------------

fn load_deck(path: &Path) -> CliResult<PresentationSdk> {
    if ext_lower(path) == "json" {
        let text = std::fs::read_to_string(path)?;
        let deck: SlideDeck = serde_json::from_str(&text)?;
        Ok(PresentationSdk::from_deck(deck))
    } else {
        let bytes = std::fs::read(path)?;
        Ok(PresentationSdk::from_pptx_bytes(&bytes)?)
    }
}

fn save_deck(path: &Path, sdk: &PresentationSdk) -> CliResult<()> {
    if ext_lower(path) == "json" {
        let text = serde_json::to_string_pretty(&sdk.deck)?;
        std::fs::write(path, text)?;
    } else {
        let bytes = sdk.to_pptx_bytes()?;
        std::fs::write(path, bytes)?;
    }
    Ok(())
}

pub fn run_slides(
    action: SlidesAction,
    file: &Path,
    slide_idx: usize,
    ops_json: &str,
    dry_run: bool,
    out: Option<&Path>,
) -> CliResult<CommandOutput> {
    let mut deck = load_deck(file)?;
    match action {
        SlidesAction::Inspect => Ok(CommandOutput::Json(deck.inspect())),
        SlidesAction::Verify => Ok(CommandOutput::Json(deck.verify())),
        SlidesAction::Patch => {
            let ops = parse_ops_array(ops_json)?;
            let (applied, diff) = deck.apply(&ops, dry_run)?;
            if !dry_run {
                let target = out.unwrap_or(file);
                save_deck(target, &deck)?;
            }
            Ok(CommandOutput::Json(json!({
                "ok": true,
                "applied": applied,
                "dryRun": dry_run,
                "diff": diff,
            })))
        }
        SlidesAction::Render => {
            let svg = deck.render_slide_svg(slide_idx)?;
            if let Some(target) = out {
                std::fs::write(target, &svg)?;
                Ok(CommandOutput::Json(json!({
                    "ok": true,
                    "out": target.display().to_string(),
                    "slide": slide_idx,
                    "bytes": svg.len(),
                })))
            } else {
                Ok(CommandOutput::Raw(svg))
            }
        }
    }
}

// ---------------------------------------------------------------------------
// Board (.mmd, .xmind, .json)
// ---------------------------------------------------------------------------

fn load_board(path: &Path) -> CliResult<BoardSdk> {
    match ext_lower(path).as_str() {
        "xmind" => {
            let bytes = std::fs::read(path)?;
            Ok(BoardSdk::from_xmind_bytes("Board", &bytes)?)
        }
        "mmd" | "mermaid" => {
            let text = std::fs::read_to_string(path)?;
            Ok(BoardSdk::from_mermaid("Board", &text))
        }
        _ => {
            let text = std::fs::read_to_string(path)?;
            let val: Value = serde_json::from_str(&text)?;
            if val.get("docId").is_some() {
                let wb: WhiteboardDoc = serde_json::from_value(val)?;
                Ok(BoardSdk::from_whiteboard(wb))
            } else if let Ok(fg) = serde_json::from_value::<FlowGraph>(val.clone()) {
                Ok(BoardSdk::from_flow_graph("Board", fg))
            } else {
                let wb: WhiteboardDoc = serde_json::from_value(val)?;
                Ok(BoardSdk::from_whiteboard(wb))
            }
        }
    }
}

pub fn run_board(
    action: BoardAction,
    file: &Path,
    out: Option<&Path>,
) -> CliResult<CommandOutput> {
    let board = load_board(file)?;
    match action {
        BoardAction::Inspect => Ok(CommandOutput::Json(board.inspect())),
        BoardAction::Verify => Ok(CommandOutput::Json(board.verify())),
        BoardAction::Render => {
            let svg = board.render_svg();
            if let Some(target) = out {
                std::fs::write(target, &svg)?;
                Ok(CommandOutput::Json(json!({
                    "ok": true,
                    "out": target.display().to_string(),
                    "bytes": svg.len(),
                })))
            } else {
                Ok(CommandOutput::Raw(svg))
            }
        }
    }
}

// ---------------------------------------------------------------------------
// Base (.json, .csv)
// ---------------------------------------------------------------------------

fn load_base(path: &Path) -> CliResult<BaseSdk> {
    let text = std::fs::read_to_string(path)?;
    if ext_lower(path) == "csv" {
        Ok(BaseSdk::from_csv("Base", &text)?)
    } else {
        Ok(BaseSdk::from_json_str(&text)?)
    }
}

fn save_base(path: &Path, sdk: &BaseSdk, table_id: Option<u64>) -> CliResult<()> {
    if ext_lower(path) == "csv" {
        std::fs::write(path, sdk.to_csv(table_id))?;
    } else {
        let json = serde_json::to_string_pretty(&sdk.snapshot)?;
        std::fs::write(path, json)?;
    }
    Ok(())
}

pub fn run_base(
    action: BaseAction,
    file: &Path,
    table: Option<u64>,
    search: &str,
    ops_json: &str,
    dry_run: bool,
    out: Option<&Path>,
) -> CliResult<CommandOutput> {
    let mut base = load_base(file)?;
    match action {
        BaseAction::Inspect => Ok(CommandOutput::Json(base.inspect())),
        BaseAction::Query => Ok(CommandOutput::Json(base.query(table, search, 200))),
        BaseAction::Verify => Ok(CommandOutput::Json(base.verify())),
        BaseAction::Patch => {
            let ops = parse_ops_array(ops_json)?;
            let (applied, diff) = base.apply(&ops, dry_run)?;
            if !dry_run {
                let target = out.unwrap_or(file);
                save_base(target, &base, table)?;
            }
            Ok(CommandOutput::Json(json!({
                "ok": true,
                "applied": applied,
                "dryRun": dry_run,
                "diff": diff,
            })))
        }
    }
}
