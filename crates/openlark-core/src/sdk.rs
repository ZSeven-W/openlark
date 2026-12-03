use std::collections::{BTreeMap, HashSet};

use openlark_collab::{id_key, parse_key, Doc, Op, ROOT};
use openlark_ooxml::board::{
    auto_layout as ooxml_auto_layout, export_mindmap_to_xmind, from_mermaid,
    parse_xmind_to_mindmap, render_board_svg, to_mermaid, BoardSvgOptions, FlowDirection,
    FlowEdge, FlowGraph, FlowNode, FlowShape, FromMermaidOptions,
};
use openlark_ooxml::csv::{format_csv, parse_csv};
use openlark_ooxml::docx::{build_docx, parse_docx};
use openlark_ooxml::markdown::{blocks_to_html, parse_html, parse_markdown, to_markdown, MdBlock, MdSpan};
use openlark_ooxml::pptx::{
    export_slides_to_pptx, parse_pptx_to_slides, render_slide_svg, PptxSlide, SlideLayout,
    SlideShape, SlideShapeKind, SlideSvgOptions,
};
use openlark_ooxml::xlsx::{read_xlsx, write_xlsx, XlsxCell, XlsxScalar, XlsxSheet, XlsxWorkbook};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use crate::base_engine::{
    export_base_to_csv, import_csv_to_base, query_records, BaseCellValue, BaseField, BaseRichRecord,
    BaseSnapshot, BaseTableSchema, FieldType, QueryRecordsOptions,
};
use crate::formula::FormulaEngine;
use crate::model::{
    col_index_to_letters, parse_a1, BoardEdge, BoardNode, SheetCell, SheetWorkbook, SlideDeck,
    SlidePage, WhiteboardDoc, Worksheet,
};

// ---------------------------------------------------------------------------
// 1. DocumentSdk (backed by `openlark_collab::Doc` + `openlark_ooxml`)
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DocHeading {
    pub block_id: String,
    pub level: u8,
    pub text: String,
}

pub struct DocumentSdk {
    doc: Doc,
}

impl DocumentSdk {
    pub fn new(client_id: u64) -> Result<Self, String> {
        Doc::new(client_id)
            .map(|doc| Self { doc })
            .map_err(|e| e.to_string())
    }

    pub fn from_doc(doc: Doc) -> Self {
        Self { doc }
    }

    pub fn doc(&self) -> &Doc {
        &self.doc
    }

    pub fn doc_mut(&mut self) -> &mut Doc {
        &mut self.doc
    }

    pub fn from_blocks(client_id: u64, blocks: &[MdBlock]) -> Result<Self, String> {
        let mut doc = Doc::new(client_id).map_err(|e| e.to_string())?;
        for b in blocks {
            let block_type = if b.kind.is_empty() { "paragraph" } else { b.kind.as_str() };
            let op = doc
                .create_block(block_type, ROOT, usize::MAX)
                .map_err(|e| e.to_string())?;
            let Op::BCreate { id, .. } = op else {
                continue;
            };
            for (k, v) in &b.props {
                doc.set_prop(id, k, v).map_err(|e| e.to_string())?;
            }
            if b.spans.is_empty() {
                if !b.text.is_empty() {
                    doc.insert_text(id, 0, &b.text).map_err(|e| e.to_string())?;
                }
            } else {
                let mut cursor = 0usize;
                for span in &b.spans {
                    let len = span.text.chars().count();
                    if len == 0 {
                        continue;
                    }
                    doc.insert_text(id, cursor, &span.text)
                        .map_err(|e| e.to_string())?;
                    for (mk, mv) in &span.marks {
                        doc.format(id, cursor, cursor + len, mk, Some(mv), None)
                            .map_err(|e| e.to_string())?;
                    }
                    cursor += len;
                }
            }
        }
        Ok(Self { doc })
    }

    pub fn from_markdown(md: &str) -> Result<Self, String> {
        let blocks = parse_markdown(md);
        Self::from_blocks(1, &blocks)
    }

    pub fn from_html(html: &str) -> Result<Self, String> {
        let blocks = parse_html(html);
        Self::from_blocks(1, &blocks)
    }

    pub fn from_docx_bytes(bytes: &[u8]) -> Result<Self, String> {
        let parsed = parse_docx(bytes).map_err(|e| e.to_string())?;
        Self::from_blocks(1, &parsed.blocks)
    }

    pub fn to_md_blocks(&mut self) -> Vec<MdBlock> {
        let view = self.doc.view();
        view.blocks
            .into_iter()
            .map(|bv| {
                let text: String = bv.spans.iter().map(|s| s.text.as_str()).collect();
                let spans: Vec<MdSpan> = bv
                    .spans
                    .into_iter()
                    .map(|s| MdSpan::with_marks(s.text, s.marks))
                    .collect();
                MdBlock {
                    kind: bv.block_type,
                    text,
                    props: bv.props,
                    spans,
                }
            })
            .collect()
    }

    pub fn to_markdown(&mut self) -> String {
        to_markdown(&self.to_md_blocks())
    }

    pub fn to_html(&mut self) -> String {
        blocks_to_html(&self.to_md_blocks())
    }

    pub fn to_docx_bytes(&mut self) -> Result<Vec<u8>, String> {
        let blocks = self.to_md_blocks();
        build_docx(&blocks).map_err(|e| e.to_string())
    }

    pub fn outline(&mut self) -> Vec<DocHeading> {
        let view = self.doc.view();
        let mut out = Vec::new();
        for b in view.blocks {
            let level = heading_level(&b.block_type, &b.props);
            if level > 0 {
                let text: String = b.spans.iter().map(|s| s.text.as_str()).collect();
                out.push(DocHeading {
                    block_id: b.id,
                    level,
                    text,
                });
            }
        }
        out
    }

    pub fn append_block(&mut self, block_type: &str, text: &str) -> Result<String, String> {
        let (norm_type, level) = normalize_block_type(block_type);
        let op = self
            .doc
            .create_block(norm_type, ROOT, usize::MAX)
            .map_err(|e| e.to_string())?;
        let Op::BCreate { id, .. } = op else {
            return Err("failed to create block".into());
        };
        if let Some(lvl) = level {
            self.doc
                .set_prop(id, "level", &lvl.to_string())
                .map_err(|e| e.to_string())?;
        }
        if !text.is_empty() {
            self.doc.insert_text(id, 0, text).map_err(|e| e.to_string())?;
        }
        Ok(id_key(id))
    }

    pub fn replace_text(&mut self, find: &str, replace: &str, all: bool) -> Result<usize, String> {
        if find.is_empty() {
            return Err("search text cannot be empty".into());
        }
        let find_chars = find.chars().count();
        let view = self.doc.view();
        let mut replaced_count = 0usize;

        for b in view.blocks {
            let Some(bid) = parse_key(&b.id) else {
                continue;
            };
            loop {
                let cur_text = self.doc.text(bid).map_err(|e| e.to_string())?;
                let Some(byte_idx) = cur_text.find(find) else {
                    break;
                };
                let char_idx = cur_text[..byte_idx].chars().count();
                self.doc
                    .delete_text(bid, char_idx, find_chars)
                    .map_err(|e| e.to_string())?;
                if !replace.is_empty() {
                    self.doc
                        .insert_text(bid, char_idx, replace)
                        .map_err(|e| e.to_string())?;
                }
                replaced_count += 1;
                if !all {
                    return Ok(replaced_count);
                }
            }
        }
        Ok(replaced_count)
    }

    pub fn delete_block(&mut self, block_id: &str) -> Result<(), String> {
        let bid = parse_key(block_id).ok_or_else(|| format!("invalid block id: {block_id}"))?;
        self.doc.delete_block(bid).map_err(|e| e.to_string())?;
        Ok(())
    }

    pub fn inspect(&mut self, detail: &str) -> Value {
        let view = self.doc.view();
        let outline = self.outline();
        let mut word_count = 0usize;
        let mut blocks_json = Vec::new();
        for b in &view.blocks {
            let text: String = b.spans.iter().map(|s| s.text.as_str()).collect();
            word_count += text.split_whitespace().count();
            if detail == "full" {
                blocks_json.push(json!({
                    "id": b.id,
                    "type": b.block_type,
                    "props": b.props,
                    "text": text,
                }));
            }
        }
        let mut res = json!({
            "blockCount": view.blocks.len(),
            "wordCount": word_count,
            "outline": outline,
        });
        if detail == "full" {
            res["blocks"] = Value::Array(blocks_json);
        }
        res
    }

    pub fn query(&mut self, text: &str, block_type: &str) -> Value {
        let kw = text.trim().to_ascii_lowercase();
        let bt = block_type.trim().to_ascii_lowercase();
        let view = self.doc.view();
        let mut matches = Vec::new();
        for b in view.blocks {
            let body: String = b.spans.iter().map(|s| s.text.as_str()).collect();
            if !bt.is_empty() && b.block_type.to_ascii_lowercase() != bt {
                continue;
            }
            if !kw.is_empty() && !body.to_ascii_lowercase().contains(&kw) {
                continue;
            }
            matches.push(json!({
                "id": b.id,
                "type": b.block_type,
                "props": b.props,
                "text": body,
            }));
        }
        json!({
            "total": matches.len(),
            "blocks": matches,
        })
    }

    pub fn apply(&mut self, ops: &[Value], dry_run: bool) -> Result<(usize, Vec<Value>), String> {
        let mut clone_doc;
        let target: &mut DocumentSdk = if dry_run {
            let state = self.doc.encode_state().map_err(|e| e.to_string())?;
            clone_doc = Self::from_doc(Doc::from_state(1, &state).map_err(|e| e.to_string())?);
            &mut clone_doc
        } else {
            self
        };

        let mut applied = 0usize;
        let mut diff = Vec::new();
        for op in ops {
            let kind = op.get("op").and_then(Value::as_str).unwrap_or("");
            match kind {
                "appendBlock" => {
                    let bt = op.get("blockType").or_else(|| op.get("type")).and_then(Value::as_str).unwrap_or("paragraph");
                    let text = op.get("text").and_then(Value::as_str).unwrap_or("");
                    let id = target.append_block(bt, text)?;
                    applied += 1;
                    diff.push(json!({ "op": "appendBlock", "id": id, "blockType": bt, "text": text }));
                }
                "replaceText" => {
                    let find = op.get("find").and_then(Value::as_str).ok_or("missing find")?;
                    let replace = op.get("replace").and_then(Value::as_str).unwrap_or("");
                    let all = op.get("all").and_then(Value::as_bool).unwrap_or(true);
                    let count = target.replace_text(find, replace, all)?;
                    applied += 1;
                    diff.push(json!({ "op": "replaceText", "find": find, "replace": replace, "count": count }));
                }
                "deleteBlock" => {
                    let bid = op.get("blockId").or_else(|| op.get("id")).and_then(Value::as_str).ok_or("missing blockId")?;
                    target.delete_block(bid)?;
                    applied += 1;
                    diff.push(json!({ "op": "deleteBlock", "blockId": bid }));
                }
                _ => return Err(format!("unsupported doc op: {kind}")),
            }
        }
        Ok((applied, diff))
    }

    pub fn verify(&mut self) -> Value {
        let view = self.doc.view();
        let mut warnings = Vec::new();
        let errors: Vec<String> = Vec::new();
        if view.blocks.is_empty() {
            warnings.push("document has no blocks".to_string());
        }
        let mut prev_level = 0u8;
        for b in &view.blocks {
            let lvl = heading_level(&b.block_type, &b.props);
            if lvl > 0 {
                let text: String = b.spans.iter().map(|s| s.text.as_str()).collect();
                if text.trim().is_empty() {
                    warnings.push(format!("empty heading at block {}", b.id));
                }
                if prev_level > 0 && lvl > prev_level + 1 {
                    warnings.push(format!(
                        "heading hierarchy jump H{prev_level} -> H{lvl} at '{}'",
                        text.trim()
                    ));
                }
                prev_level = lvl;
            }
        }
        if let Some(first) = view.blocks.first() {
            if heading_level(&first.block_type, &first.props) == 0 && view.blocks.len() > 3 {
                warnings.push("document does not start with a heading".to_string());
            }
        }
        json!({
            "ok": errors.is_empty(),
            "blockCount": view.blocks.len(),
            "errors": errors,
            "warnings": warnings,
        })
    }
}

fn heading_level(block_type: &str, props: &BTreeMap<String, String>) -> u8 {
    match block_type {
        "heading1" | "h1" => 1,
        "heading2" | "h2" => 2,
        "heading3" | "h3" => 3,
        "heading4" | "h4" => 4,
        "heading" => props
            .get("level")
            .and_then(|v| v.parse::<u8>().ok())
            .unwrap_or(1),
        _ => 0,
    }
}

fn normalize_block_type(bt: &str) -> (&str, Option<u8>) {
    match bt {
        "h1" | "heading1" => ("heading", Some(1)),
        "h2" | "heading2" => ("heading", Some(2)),
        "h3" | "heading3" => ("heading", Some(3)),
        "h4" | "heading4" => ("heading", Some(4)),
        other => (other, None),
    }
}

// ---------------------------------------------------------------------------
// 2. WorkbookSdk (multi-sheet `SheetWorkbook` + incremental `FormulaEngine`)
// ---------------------------------------------------------------------------

pub struct WorkbookSdk {
    pub workbook: SheetWorkbook,
    pub engine: FormulaEngine,
}

impl WorkbookSdk {
    pub fn new(title: impl Into<String>) -> Self {
        let mut engine = FormulaEngine::new();
        engine.ensure_sheet("Sheet1");
        Self {
            workbook: SheetWorkbook {
                doc_id: 1,
                title: title.into(),
                revision: 1,
                sheets: vec![Worksheet {
                    id: 1,
                    title: "Sheet1".to_string(),
                    rows: 100,
                    cols: 26,
                    cells: Vec::new(),
                }],
            },
            engine,
        }
    }

    pub fn from_workbook(wb: SheetWorkbook) -> Self {
        let mut engine = FormulaEngine::new();
        engine.load_workbook(&wb);
        let mut sdk = Self {
            workbook: wb,
            engine,
        };
        sdk.recalculate();
        sdk
    }

    pub fn from_csv(sheet_name: impl Into<String>, csv_text: &str) -> Result<Self, String> {
        let rows = parse_csv(csv_text);
        let name = sheet_name.into();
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
            title: name.clone(),
            revision: 1,
            sheets: vec![Worksheet {
                id: 1,
                title: name,
                rows: rows.len().max(1),
                cols: max_cols,
                cells,
            }],
        };
        Ok(Self::from_workbook(wb))
    }

    pub fn from_xlsx_bytes(bytes: &[u8]) -> Result<Self, String> {
        let imported = read_xlsx(bytes).map_err(|e| e.to_string())?;
        let mut sheets = Vec::with_capacity(imported.workbook.sheets.len());
        let mut engine = FormulaEngine::new();
        for dn in &imported.workbook.defined_names {
            let _ = engine.define_name(&dn.name, &dn.reference);
        }
        for (idx, xs) in imported.workbook.sheets.into_iter().enumerate() {
            engine.ensure_sheet(&xs.name);
            let mut max_r = 1usize;
            let mut max_c = 1usize;
            let mut cells = Vec::with_capacity(xs.cells.len());
            for xc in xs.cells {
                let r = xc.row as usize;
                let c = xc.col as usize;
                max_r = max_r.max(r + 1);
                max_c = max_c.max(c + 1);
                let raw = if let Some(f) = xc.formula {
                    if f.starts_with('=') {
                        f
                    } else {
                        format!("={f}")
                    }
                } else {
                    match xc.value {
                        Some(XlsxScalar::String(s)) => s,
                        Some(XlsxScalar::Number(n)) => {
                            if (n - n.round()).abs() < 1e-9 && n.abs() < 9e15 {
                                format!("{}", n.round() as i64)
                            } else {
                                n.to_string()
                            }
                        }
                        Some(XlsxScalar::Boolean(b)) => {
                            if b {
                                "TRUE".to_string()
                            } else {
                                "FALSE".to_string()
                            }
                        }
                        Some(XlsxScalar::Error(e)) => e.error,
                        None => String::new(),
                    }
                };
                if let Some(fmt) = xc.style.as_ref().and_then(|st| st.num_fmt.as_deref()) {
                    engine.set_numfmt(&xs.name, r, c, fmt);
                }
                if !raw.is_empty() {
                    engine.set_cell(&xs.name, r, c, raw.clone());
                    cells.push(SheetCell {
                        a1: format!("{}{}", col_index_to_letters(c), r + 1),
                        row: r,
                        col: c,
                        raw,
                        computed: String::new(),
                    });
                }
            }
            sheets.push(Worksheet {
                id: (idx + 1) as u64,
                title: xs.name,
                rows: max_r,
                cols: max_c,
                cells,
            });
        }
        if sheets.is_empty() {
            return Ok(Self::new("Workbook"));
        }
        let wb = SheetWorkbook {
            doc_id: 1,
            title: "Workbook".to_string(),
            revision: 1,
            sheets,
        };
        let mut sdk = Self {
            workbook: wb,
            engine,
        };
        sdk.recalculate();
        Ok(sdk)
    }

    pub fn to_xlsx_bytes(&self) -> Result<Vec<u8>, String> {
        let mut xsheets = Vec::with_capacity(self.workbook.sheets.len());
        for ws in &self.workbook.sheets {
            let mut xcells = Vec::with_capacity(ws.cells.len());
            for cell in &ws.cells {
                let xc = if cell.raw.trim().starts_with('=') {
                    let cached = if let Ok(n) = cell.computed.parse::<f64>() {
                        Some(XlsxScalar::Number(n))
                    } else if cell.computed.is_empty() {
                        None
                    } else {
                        Some(XlsxScalar::String(cell.computed.clone()))
                    };
                    XlsxCell::formula(cell.row as u32, cell.col as u32, cell.raw.trim(), cached)
                } else if let Ok(n) = cell.raw.trim().parse::<f64>() {
                    XlsxCell::number(cell.row as u32, cell.col as u32, n)
                } else if cell.raw.eq_ignore_ascii_case("TRUE") {
                    XlsxCell::boolean(cell.row as u32, cell.col as u32, true)
                } else if cell.raw.eq_ignore_ascii_case("FALSE") {
                    XlsxCell::boolean(cell.row as u32, cell.col as u32, false)
                } else {
                    XlsxCell::string(cell.row as u32, cell.col as u32, cell.raw.clone())
                };
                xcells.push(xc);
            }
            xsheets.push(XlsxSheet {
                name: ws.title.clone(),
                cells: xcells,
                ..Default::default()
            });
        }
        let xwb = XlsxWorkbook {
            sheets: xsheets,
            defined_names: Vec::new(),
        };
        write_xlsx(&xwb).map_err(|e| e.to_string())
    }

    pub fn to_csv(&self, sheet_idx: usize) -> String {
        let Some(ws) = self.workbook.sheets.get(sheet_idx) else {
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
        format_csv(&grid)
    }

    pub fn recalculate(&mut self) {
        self.engine.recalculate_dirty();
        for ws in &mut self.workbook.sheets {
            let title = ws.title.clone();
            self.engine.sync_to_worksheet(&title, ws);
        }
    }

    pub fn set_cell(&mut self, sheet_name: Option<&str>, a1: &str, raw: &str) -> Result<(), String> {
        let (r, c) = parse_a1(a1).ok_or_else(|| format!("invalid cell reference: {a1}"))?;
        let target_idx = match sheet_name {
            Some(name) => self
                .workbook
                .sheets
                .iter()
                .position(|s| s.title == name)
                .ok_or_else(|| format!("sheet not found: {name}"))?,
            None => 0,
        };
        let title = {
            let ws = &mut self.workbook.sheets[target_idx];
            ws.rows = ws.rows.max(r + 1);
            ws.cols = ws.cols.max(c + 1);
            ws.set_cell_raw(r, c, raw);
            ws.title.clone()
        };
        self.engine.set_cell(&title, r, c, raw);
        self.recalculate();
        Ok(())
    }

    pub fn add_sheet(&mut self, name: &str) -> Result<(), String> {
        if self.workbook.sheets.iter().any(|s| s.title == name) {
            return Err(format!("sheet already exists: {name}"));
        }
        let next_id = self.workbook.sheets.iter().map(|s| s.id).max().unwrap_or(0) + 1;
        self.workbook.sheets.push(Worksheet {
            id: next_id,
            title: name.to_string(),
            rows: 100,
            cols: 26,
            cells: Vec::new(),
        });
        self.engine.ensure_sheet(name);
        Ok(())
    }

    pub fn inspect(&self, detail: &str) -> Value {
        let mut sheet_summaries = Vec::new();
        let mut total_cells = 0usize;
        let mut total_formulas = 0usize;
        let mut total_errors = 0usize;

        for ws in &self.workbook.sheets {
            let f_count = ws.cells.iter().filter(|c| c.raw.trim().starts_with('=')).count();
            let e_count = ws.cells.iter().filter(|c| c.computed.starts_with('#')).count();
            total_cells += ws.cells.len();
            total_formulas += f_count;
            total_errors += e_count;
            let mut s_val = json!({
                "id": ws.id,
                "name": ws.title,
                "rows": ws.rows,
                "cols": ws.cols,
                "cellCount": ws.cells.len(),
                "formulaCount": f_count,
                "errorCount": e_count,
            });
            if detail == "full" {
                s_val["cells"] = json!(ws.cells);
            }
            sheet_summaries.push(s_val);
        }

        json!({
            "title": self.workbook.title,
            "sheetCount": self.workbook.sheets.len(),
            "totalCells": total_cells,
            "totalFormulas": total_formulas,
            "totalErrors": total_errors,
            "sheets": sheet_summaries,
        })
    }

    pub fn query(
        &self,
        sheet: &str,
        search: &str,
        only_formulas: bool,
        only_errors: bool,
        limit: usize,
    ) -> Value {
        let kw = search.trim().to_ascii_lowercase();
        let cap = if limit == 0 { 200 } else { limit };
        let mut hits = Vec::new();
        for ws in &self.workbook.sheets {
            if !sheet.is_empty() && !ws.title.eq_ignore_ascii_case(sheet) {
                continue;
            }
            for c in &ws.cells {
                let is_formula = c.raw.trim().starts_with('=');
                let is_err = c.computed.starts_with('#');
                if only_formulas && !is_formula {
                    continue;
                }
                if only_errors && !is_err {
                    continue;
                }
                if !kw.is_empty()
                    && !c.a1.to_ascii_lowercase().contains(&kw)
                    && !c.raw.to_ascii_lowercase().contains(&kw)
                    && !c.computed.to_ascii_lowercase().contains(&kw)
                {
                    continue;
                }
                hits.push(json!({
                    "sheet": ws.title,
                    "a1": c.a1,
                    "row": c.row,
                    "col": c.col,
                    "raw": c.raw,
                    "computed": c.computed,
                }));
                if hits.len() >= cap {
                    break;
                }
            }
        }
        json!({
            "total": hits.len(),
            "cells": hits,
        })
    }

    pub fn apply(&mut self, ops: &[Value], dry_run: bool) -> Result<(usize, Vec<Value>), String> {
        let mut clone_sdk;
        let target: &mut WorkbookSdk = if dry_run {
            clone_sdk = Self::from_workbook(self.workbook.clone());
            &mut clone_sdk
        } else {
            self
        };

        let mut applied = 0usize;
        let mut diff = Vec::new();
        for op in ops {
            let kind = op.get("op").and_then(Value::as_str).unwrap_or("");
            match kind {
                "setCell" => {
                    let sheet = op.get("sheet").and_then(Value::as_str);
                    let a1 = op.get("a1").and_then(Value::as_str).ok_or("missing a1")?;
                    let raw = op.get("raw").or_else(|| op.get("value")).and_then(Value::as_str).unwrap_or("");
                    target.set_cell(sheet, a1, raw)?;
                    applied += 1;
                    diff.push(json!({ "op": "setCell", "sheet": sheet, "a1": a1, "raw": raw }));
                }
                "addSheet" => {
                    let name = op.get("name").or_else(|| op.get("title")).and_then(Value::as_str).ok_or("missing sheet name")?;
                    target.add_sheet(name)?;
                    applied += 1;
                    diff.push(json!({ "op": "addSheet", "name": name }));
                }
                _ => return Err(format!("unsupported sheet op: {kind}")),
            }
        }
        Ok((applied, diff))
    }

    pub fn verify(&self) -> Value {
        let mut diagnostics = Vec::new();
        for ws in &self.workbook.sheets {
            for c in &ws.cells {
                if c.computed.starts_with('#') {
                    diagnostics.push(json!({
                        "sheet": ws.title,
                        "a1": c.a1,
                        "raw": c.raw,
                        "error": c.computed,
                    }));
                }
            }
        }
        json!({
            "ok": diagnostics.is_empty(),
            "errorCount": diagnostics.len(),
            "diagnostics": diagnostics,
        })
    }
}

// ---------------------------------------------------------------------------
// 3. PresentationSdk (`SlideDeck` + PPTX & 16:9 SVG via `openlark_ooxml`)
// ---------------------------------------------------------------------------

pub struct PresentationSdk {
    pub deck: SlideDeck,
}

impl PresentationSdk {
    pub fn from_deck(deck: SlideDeck) -> Self {
        Self { deck }
    }

    pub fn from_pptx_bytes(bytes: &[u8]) -> Result<Self, String> {
        let res = parse_pptx_to_slides(bytes).map_err(|e| e.to_string())?;
        let pages = res
            .pages
            .into_iter()
            .enumerate()
            .map(|(i, p)| {
                let bullets: Vec<String> = p
                    .body
                    .lines()
                    .map(str::trim)
                    .filter(|l| !l.is_empty())
                    .map(str::to_string)
                    .collect();
                SlidePage {
                    id: (i + 1) as u64,
                    title: p.title,
                    subtitle: String::new(),
                    bullets,
                    accent_hex: "#1456F0".to_string(),
                    notes: p.notes,
                    elements: Vec::new(),
                }
            })
            .collect();
        Ok(Self {
            deck: SlideDeck {
                doc_id: 1,
                title: "Presentation".to_string(),
                revision: 1,
                pages,
            },
        })
    }

    fn to_pptx_slides(&self) -> Vec<PptxSlide> {
        self.deck
            .pages
            .iter()
            .map(|p| {
                let mut body_lines = Vec::new();
                if !p.subtitle.is_empty() {
                    body_lines.push(p.subtitle.clone());
                }
                body_lines.extend(p.bullets.clone());
                let shapes: Vec<SlideShape> = p
                    .elements
                    .iter()
                    .map(|el| SlideShape {
                        id: format!("el-{}", el.id),
                        kind: SlideShapeKind::Rectangle,
                        x: (el.x as f64) / 10.0,
                        y: (el.y as f64) / 10.0,
                        color: el.accent_hex.clone(),
                        width: Some(if el.w > 0 { (el.w as f64) / 10.0 } else { 30.0 }),
                        height: Some(if el.h > 0 { (el.h as f64) / 10.0 } else { 20.0 }),
                        text: Some(format!("{}\n{}", el.title, el.body).trim().to_string()),
                        ..Default::default()
                    })
                    .collect();
                PptxSlide {
                    title: p.title.clone(),
                    body: body_lines.join("\n"),
                    background: "#FFFFFF".to_string(),
                    layout: if p.bullets.is_empty() && p.elements.is_empty() {
                        SlideLayout::Title
                    } else {
                        SlideLayout::Default
                    },
                    notes: p.notes.clone(),
                    hidden: false,
                    shapes,
                }
            })
            .collect()
    }

    pub fn to_pptx_bytes(&self) -> Result<Vec<u8>, String> {
        export_slides_to_pptx(&self.to_pptx_slides()).map_err(|e| e.to_string())
    }

    pub fn render_slide_svg(&self, slide_index: usize) -> Result<String, String> {
        let slides = self.to_pptx_slides();
        let page = slides
            .get(slide_index)
            .ok_or_else(|| format!("slide index {slide_index} out of range"))?;
        Ok(render_slide_svg(page, &SlideSvgOptions::default()))
    }

    pub fn inspect(&self) -> Value {
        json!({
            "title": self.deck.title,
            "slideCount": self.deck.pages.len(),
            "slides": self.deck.pages.iter().enumerate().map(|(i, p)| json!({
                "index": i,
                "id": p.id,
                "title": p.title,
                "subtitle": p.subtitle,
                "bulletCount": p.bullets.len(),
                "elementCount": p.elements.len(),
                "hasNotes": !p.notes.trim().is_empty(),
            })).collect::<Vec<_>>(),
        })
    }

    pub fn apply(&mut self, ops: &[Value], dry_run: bool) -> Result<(usize, Vec<Value>), String> {
        let mut clone_sdk;
        let target = if dry_run {
            clone_sdk = Self::from_deck(self.deck.clone());
            &mut clone_sdk
        } else {
            self
        };
        let mut applied = 0usize;
        let mut diff = Vec::new();
        for op in ops {
            let kind = op.get("op").and_then(Value::as_str).unwrap_or("");
            match kind {
                "addSlide" => {
                    let next_id = target.deck.pages.iter().map(|p| p.id).max().unwrap_or(0) + 1;
                    let title = op.get("title").and_then(Value::as_str).unwrap_or("Untitled").to_string();
                    let subtitle = op.get("subtitle").and_then(Value::as_str).unwrap_or("").to_string();
                    let bullets: Vec<String> = op
                        .get("bullets")
                        .and_then(Value::as_array)
                        .map(|arr| arr.iter().filter_map(Value::as_str).map(str::to_string).collect())
                        .unwrap_or_default();
                    target.deck.pages.push(SlidePage {
                        id: next_id,
                        title: title.clone(),
                        subtitle,
                        bullets,
                        accent_hex: "#1456F0".to_string(),
                        notes: op.get("notes").and_then(Value::as_str).unwrap_or("").to_string(),
                        elements: Vec::new(),
                    });
                    applied += 1;
                    diff.push(json!({ "op": "addSlide", "id": next_id, "title": title }));
                }
                "updateSlide" => {
                    let idx = op.get("index").and_then(Value::as_u64).ok_or("missing index")? as usize;
                    let page = target.deck.pages.get_mut(idx).ok_or("slide index out of range")?;
                    if let Some(t) = op.get("title").and_then(Value::as_str) {
                        page.title = t.to_string();
                    }
                    if let Some(st) = op.get("subtitle").and_then(Value::as_str) {
                        page.subtitle = st.to_string();
                    }
                    if let Some(bs) = op.get("bullets").and_then(Value::as_array) {
                        page.bullets = bs.iter().filter_map(Value::as_str).map(str::to_string).collect();
                    }
                    if let Some(n) = op.get("notes").and_then(Value::as_str) {
                        page.notes = n.to_string();
                    }
                    applied += 1;
                    diff.push(json!({ "op": "updateSlide", "index": idx }));
                }
                "deleteSlide" => {
                    let idx = op.get("index").and_then(Value::as_u64).ok_or("missing index")? as usize;
                    if idx >= target.deck.pages.len() {
                        return Err("slide index out of range".into());
                    }
                    target.deck.pages.remove(idx);
                    applied += 1;
                    diff.push(json!({ "op": "deleteSlide", "index": idx }));
                }
                _ => return Err(format!("unsupported slide op: {kind}")),
            }
        }
        target.deck.revision += 1;
        Ok((applied, diff))
    }

    pub fn verify(&self) -> Value {
        let mut warnings = Vec::new();
        for (i, p) in self.deck.pages.iter().enumerate() {
            if p.title.trim().is_empty() {
                warnings.push(format!("slide {} has empty title", i + 1));
            }
            if p.bullets.is_empty() && p.elements.is_empty() && p.subtitle.trim().is_empty() {
                warnings.push(format!("slide {} ('{}') has no body content", i + 1, p.title));
            }
            if p.bullets.len() > 8 {
                warnings.push(format!(
                    "slide {} ('{}') has {} bullets (>8 may overflow)",
                    i + 1,
                    p.title,
                    p.bullets.len()
                ));
            }
            let total_chars: usize = p.bullets.iter().map(|b| b.chars().count()).sum();
            if total_chars > 600 {
                warnings.push(format!(
                    "slide {} ('{}') text length {total_chars} chars may overflow 16:9 canvas",
                    i + 1,
                    p.title
                ));
            }
        }
        json!({
            "ok": true,
            "slideCount": self.deck.pages.len(),
            "warnings": warnings,
        })
    }
}

// ---------------------------------------------------------------------------
// 4. BoardSdk (`WhiteboardDoc` + `FlowGraph` + Mermaid / XMind / SVG)
// ---------------------------------------------------------------------------

pub struct BoardSdk {
    pub doc: WhiteboardDoc,
    pub graph: FlowGraph,
}

impl BoardSdk {
    pub fn from_whiteboard(doc: WhiteboardDoc) -> Self {
        let nodes: Vec<FlowNode> = doc
            .nodes
            .iter()
            .map(|n| FlowNode {
                id: n.id.clone(),
                x: n.x as f64,
                y: n.y as f64,
                w: n.w as f64,
                h: n.h as f64,
                shape: match n.kind.as_str() {
                    "diamond" => FlowShape::Diamond,
                    "circle" | "ellipse" => FlowShape::Ellipse,
                    "sticky" => FlowShape::Sticky,
                    _ => FlowShape::Rect,
                },
                text: n.label.clone(),
                fill: Some(n.color_hex.clone()),
                ..Default::default()
            })
            .collect();
        let edges: Vec<FlowEdge> = doc
            .edges
            .iter()
            .enumerate()
            .map(|(i, e)| FlowEdge {
                id: format!("e-{i}"),
                from: e.from.clone(),
                to: e.to.clone(),
                label: if e.label.is_empty() {
                    None
                } else {
                    Some(e.label.clone())
                },
                ..Default::default()
            })
            .collect();
        let graph = FlowGraph {
            nodes,
            edges,
            ..Default::default()
        };
        Self { doc, graph }
    }

    pub fn from_flow_graph(title: impl Into<String>, graph: FlowGraph) -> Self {
        let nodes = graph
            .nodes
            .iter()
            .map(|n| BoardNode {
                id: n.id.clone(),
                label: n.text.clone(),
                x: n.x as f32,
                y: n.y as f32,
                w: n.w as f32,
                h: n.h as f32,
                color_hex: n.fill.clone().unwrap_or_else(|| "#E8F1FF".to_string()),
                kind: format!("{:?}", n.shape).to_ascii_lowercase(),
            })
            .collect();
        let edges = graph
            .edges
            .iter()
            .map(|e| BoardEdge {
                from: e.from.clone(),
                to: e.to.clone(),
                label: e.label.clone().unwrap_or_default(),
            })
            .collect();
        Self {
            doc: WhiteboardDoc {
                doc_id: 1,
                title: title.into(),
                revision: 1,
                nodes,
                edges,
            },
            graph,
        }
    }

    pub fn from_mermaid(title: impl Into<String>, code: &str) -> Self {
        let graph = from_mermaid(code, &FromMermaidOptions::default());
        Self::from_flow_graph(title, graph)
    }

    pub fn from_xmind_bytes(title: impl Into<String>, bytes: &[u8]) -> Result<Self, String> {
        let res = parse_xmind_to_mindmap(bytes, &Default::default()).map_err(|e| e.to_string())?;
        let graph = FlowGraph {
            mind: res.mind,
            mind_collapsed: res.mind_collapsed,
            mind_styles: res.mind_styles,
            mind_paints: res.mind_paints,
            mind_text_formats: res.mind_text_formats,
            mind_descriptions: res.mind_descriptions,
            ..Default::default()
        };
        Ok(Self::from_flow_graph(title, graph))
    }

    pub fn to_mermaid(&self) -> String {
        to_mermaid(&self.graph)
    }

    pub fn to_xmind_bytes(&self) -> Result<Vec<u8>, String> {
        export_mindmap_to_xmind(&self.graph).map_err(|e| e.to_string())
    }

    pub fn auto_layout(&mut self, direction: FlowDirection) {
        self.graph = ooxml_auto_layout(self.graph.clone(), direction);
        for node in &mut self.doc.nodes {
            if let Some(gn) = self.graph.nodes.iter().find(|x| x.id == node.id) {
                node.x = gn.x as f32;
                node.y = gn.y as f32;
                node.w = gn.w as f32;
                node.h = gn.h as f32;
            }
        }
    }

    pub fn render_svg(&self) -> String {
        render_board_svg(&self.graph, &BoardSvgOptions::default())
    }

    pub fn inspect(&self) -> Value {
        json!({
            "title": self.doc.title,
            "nodeCount": self.graph.nodes.len(),
            "edgeCount": self.graph.edges.len(),
            "mindTopicCount": self.graph.mind.len(),
            "nodes": self.graph.nodes.iter().map(|n| json!({
                "id": n.id,
                "text": n.text,
                "x": n.x,
                "y": n.y,
                "w": n.w,
                "h": n.h,
            })).collect::<Vec<_>>(),
            "edges": self.graph.edges.iter().map(|e| json!({
                "from": e.from,
                "to": e.to,
                "label": e.label,
            })).collect::<Vec<_>>(),
        })
    }

    pub fn verify(&self) -> Value {
        let mut errors = Vec::new();
        let mut warnings = Vec::new();
        let mut node_ids = HashSet::new();
        for n in &self.graph.nodes {
            if !node_ids.insert(n.id.clone()) {
                errors.push(format!("duplicate node id: {}", n.id));
            }
        }
        let mut connected = HashSet::new();
        for e in &self.graph.edges {
            if !node_ids.contains(&e.from) {
                errors.push(format!("dangling edge source: {}", e.from));
            }
            if !node_ids.contains(&e.to) {
                errors.push(format!("dangling edge target: {}", e.to));
            }
            connected.insert(e.from.clone());
            connected.insert(e.to.clone());
        }
        if self.graph.nodes.len() > 1 {
            for n in &self.graph.nodes {
                if !connected.contains(&n.id) {
                    warnings.push(format!("isolated node: {} ('{}')", n.id, n.text));
                }
            }
        }
        json!({
            "ok": errors.is_empty(),
            "nodeCount": self.graph.nodes.len(),
            "edgeCount": self.graph.edges.len(),
            "errors": errors,
            "warnings": warnings,
        })
    }
}

// ---------------------------------------------------------------------------
// 5. BaseSdk (multi-table `base_engine` + CSV import/export)
// ---------------------------------------------------------------------------

pub struct BaseSdk {
    pub snapshot: BaseSnapshot,
}

impl BaseSdk {
    pub fn from_snapshot(snapshot: BaseSnapshot) -> Self {
        Self { snapshot }
    }

    pub fn from_json_str(s: &str) -> Result<Self, String> {
        let snap: BaseSnapshot = serde_json::from_str(s).map_err(|e| e.to_string())?;
        Ok(Self { snapshot: snap })
    }

    pub fn from_csv(name: &str, csv_text: &str) -> Result<Self, String> {
        let snap = import_csv_to_base(name, csv_text)?;
        Ok(Self { snapshot: snap })
    }

    pub fn to_csv(&self, table_id: Option<u64>) -> String {
        let tid = table_id
            .or_else(|| self.snapshot.tables.first().map(|t| t.id))
            .unwrap_or(1);
        export_base_to_csv(&self.snapshot, tid)
    }

    pub fn inspect(&self) -> Value {
        json!({
            "name": self.snapshot.name,
            "tableCount": self.snapshot.tables.len(),
            "fieldCount": self.snapshot.fields.len(),
            "recordCount": self.snapshot.records.len(),
            "viewCount": self.snapshot.views.len(),
            "tables": self.snapshot.tables.iter().map(|t| json!({
                "id": t.id,
                "name": t.name,
                "fields": self.snapshot.table_fields(t.id),
                "recordCount": self.snapshot.table_records(t.id).len(),
            })).collect::<Vec<_>>(),
        })
    }

    pub fn query(&self, table_id: Option<u64>, search: &str, limit: usize) -> Value {
        let tid = table_id
            .or_else(|| self.snapshot.tables.first().map(|t| t.id))
            .unwrap_or(1);
        let fields: Vec<BaseField> = self.snapshot.table_fields(tid).into_iter().cloned().collect();
        let records: Vec<BaseRichRecord> =
            self.snapshot.table_records(tid).into_iter().cloned().collect();
        let res = query_records(
            &records,
            &fields,
            &QueryRecordsOptions {
                search: if search.is_empty() {
                    None
                } else {
                    Some(search.to_string())
                },
                limit: if limit == 0 { None } else { Some(limit) },
                ..Default::default()
            },
        );
        json!(res)
    }

    pub fn apply(&mut self, ops: &[Value], dry_run: bool) -> Result<(usize, Vec<Value>), String> {
        let mut clone_sdk;
        let target = if dry_run {
            clone_sdk = Self::from_snapshot(self.snapshot.clone());
            &mut clone_sdk
        } else {
            self
        };
        let default_tid = target
            .snapshot
            .tables
            .first()
            .map(|t| t.id)
            .unwrap_or(1);
        let mut applied = 0usize;
        let mut diff = Vec::new();
        for op in ops {
            let kind = op.get("op").and_then(Value::as_str).unwrap_or("");
            let tid = op.get("tableId").and_then(Value::as_u64).unwrap_or(default_tid);
            match kind {
                "addRecord" => {
                    let next_id = target.snapshot.records.iter().map(|r| r.id).max().unwrap_or(0) + 1;
                    let cells: BTreeMap<String, BaseCellValue> = op
                        .get("cells")
                        .cloned()
                        .map(serde_json::from_value)
                        .transpose()
                        .map_err(|e| e.to_string())?
                        .unwrap_or_default();
                    target.snapshot.records.push(BaseRichRecord {
                        id: next_id,
                        base_id: 1,
                        table_id: tid,
                        cells,
                        position: target.snapshot.records.len() as i32,
                        creator_id: None,
                        created_at: None,
                        updated_at: None,
                    });
                    target.snapshot.recalculate_table(tid);
                    applied += 1;
                    diff.push(json!({ "op": "addRecord", "id": next_id, "tableId": tid }));
                }
                "addField" => {
                    let next_id = target.snapshot.fields.iter().map(|f| f.id).max().unwrap_or(0) + 1;
                    let name = op.get("name").and_then(Value::as_str).ok_or("missing field name")?.to_string();
                    let ft: FieldType = op
                        .get("fieldType")
                        .or_else(|| op.get("type"))
                        .cloned()
                        .map(serde_json::from_value)
                        .transpose()
                        .map_err(|e| e.to_string())?
                        .unwrap_or(FieldType::Text);
                    if target.snapshot.tables.iter().all(|t| t.id != tid) {
                        target.snapshot.tables.push(BaseTableSchema {
                            id: tid,
                            base_id: 1,
                            name: format!("Table {tid}"),
                            position: 0,
                            is_default: true,
                        });
                    }
                    target.snapshot.fields.push(BaseField {
                        id: next_id,
                        table_id: tid,
                        target_table_id: None,
                        link_field_id: None,
                        lookup_field_id: None,
                        name: name.clone(),
                        field_type: ft,
                        is_primary: false,
                        description: None,
                        options: Vec::new(),
                        option_colors: Vec::new(),
                        formula: op.get("formula").and_then(Value::as_str).map(str::to_string),
                        position: target.snapshot.fields.len() as i32,
                        multiple: false,
                        default_value: None,
                    });
                    applied += 1;
                    diff.push(json!({ "op": "addField", "id": next_id, "name": name }));
                }
                "deleteRecord" => {
                    let rid = op.get("recordId").or_else(|| op.get("id")).and_then(Value::as_u64).ok_or("missing recordId")?;
                    let before = target.snapshot.records.len();
                    target.snapshot.records.retain(|r| r.id != rid);
                    if target.snapshot.records.len() == before {
                        return Err(format!("record {rid} not found"));
                    }
                    applied += 1;
                    diff.push(json!({ "op": "deleteRecord", "recordId": rid }));
                }
                _ => return Err(format!("unsupported base op: {kind}")),
            }
        }
        Ok((applied, diff))
    }

    pub fn verify(&self) -> Value {
        json!(self.snapshot.verify())
    }
}

// ---------------------------------------------------------------------------
// 6. Unified 19 Local File Tools (`list_local_tools` + `dispatch_tool`)
// ---------------------------------------------------------------------------

pub fn list_local_tools() -> Vec<Value> {
    let path_prop = json!({ "type": "string", "description": "Local file path" });
    vec![
        json!({ "name": "sheet_inspect", "description": "Inspect an .xlsx or .csv workbook structure, cell counts, formulas, and error summary.", "inputSchema": { "type": "object", "required": ["path"], "properties": { "path": path_prop, "detail": { "type": "string", "enum": ["summary", "standard", "full"] } } } }),
        json!({ "name": "sheet_query", "description": "Search cells in an .xlsx or .csv workbook by sheet, keyword, formulas, or errors.", "inputSchema": { "type": "object", "required": ["path"], "properties": { "path": path_prop, "sheet": { "type": "string" }, "search": { "type": "string" }, "onlyFormulas": { "type": "boolean" }, "onlyErrors": { "type": "boolean" }, "limit": { "type": "number" } } } }),
        json!({ "name": "sheet_patch", "description": "Atomically apply SheetOp edits (setCell, addSheet) with optional dryRun and save.", "inputSchema": { "type": "object", "required": ["path", "ops"], "properties": { "path": path_prop, "outPath": path_prop, "ops": { "type": "array" }, "dryRun": { "type": "boolean" } } } }),
        json!({ "name": "sheet_verify", "description": "Verify all workbook formulas and report error diagnostics.", "inputSchema": { "type": "object", "required": ["path"], "properties": { "path": path_prop } } }),
        json!({ "name": "doc_inspect", "description": "Inspect a .docx, .md, or .html document outline, block count, and word count.", "inputSchema": { "type": "object", "required": ["path"], "properties": { "path": path_prop, "detail": { "type": "string", "enum": ["summary", "standard", "full"] } } } }),
        json!({ "name": "doc_query", "description": "Search blocks in a .docx, .md, or .html document by text or block type.", "inputSchema": { "type": "object", "required": ["path"], "properties": { "path": path_prop, "text": { "type": "string" }, "type": { "type": "string" } } } }),
        json!({ "name": "doc_patch", "description": "Atomically apply DocOp edits (appendBlock, replaceText, deleteBlock) with optional dryRun.", "inputSchema": { "type": "object", "required": ["path", "ops"], "properties": { "path": path_prop, "outPath": path_prop, "ops": { "type": "array" }, "dryRun": { "type": "boolean" } } } }),
        json!({ "name": "doc_verify", "description": "Verify document heading hierarchy and structure.", "inputSchema": { "type": "object", "required": ["path"], "properties": { "path": path_prop } } }),
        json!({ "name": "slides_inspect", "description": "Inspect a .pptx presentation outline and slide contents.", "inputSchema": { "type": "object", "required": ["path"], "properties": { "path": path_prop } } }),
        json!({ "name": "slides_patch", "description": "Atomically apply slide mutations (addSlide, updateSlide, deleteSlide) with optional dryRun.", "inputSchema": { "type": "object", "required": ["path", "ops"], "properties": { "path": path_prop, "outPath": path_prop, "ops": { "type": "array" }, "dryRun": { "type": "boolean" } } } }),
        json!({ "name": "slides_verify", "description": "Audit a .pptx presentation for empty slides and text overflow.", "inputSchema": { "type": "object", "required": ["path"], "properties": { "path": path_prop } } }),
        json!({ "name": "slides_render_svg", "description": "Render a slide from a .pptx deck to a deterministic 16:9 SVG string.", "inputSchema": { "type": "object", "required": ["path"], "properties": { "path": path_prop, "slideIndex": { "type": "number" } } } }),
        json!({ "name": "board_inspect", "description": "Inspect a Mermaid (.mmd), XMind (.xmind), or JSON whiteboard graph.", "inputSchema": { "type": "object", "required": ["path"], "properties": { "path": path_prop } } }),
        json!({ "name": "board_verify", "description": "Verify whiteboard graph topology (dangling edges, isolated nodes).", "inputSchema": { "type": "object", "required": ["path"], "properties": { "path": path_prop } } }),
        json!({ "name": "board_render_svg", "description": "Render a whiteboard (.mmd / .xmind / .json) to SVG.", "inputSchema": { "type": "object", "required": ["path"], "properties": { "path": path_prop } } }),
        json!({ "name": "base_inspect", "description": "Inspect a OpenLark Base (.json or .csv) tables, field schemas, and record counts.", "inputSchema": { "type": "object", "required": ["path"], "properties": { "path": path_prop } } }),
        json!({ "name": "base_query", "description": "Query Base records by tableId and search keyword.", "inputSchema": { "type": "object", "required": ["path"], "properties": { "path": path_prop, "tableId": { "type": "number" }, "search": { "type": "string" }, "limit": { "type": "number" } } } }),
        json!({ "name": "base_patch", "description": "Atomically apply BasePatchOps (addRecord, addField, deleteRecord) with optional dryRun.", "inputSchema": { "type": "object", "required": ["path", "ops"], "properties": { "path": path_prop, "outPath": path_prop, "ops": { "type": "array" }, "dryRun": { "type": "boolean" } } } }),
        json!({ "name": "base_verify", "description": "Verify Base schema consistency and duplicate field names.", "inputSchema": { "type": "object", "required": ["path"], "properties": { "path": path_prop } } }),
    ]
}

#[cfg(target_arch = "wasm32")]
pub fn dispatch_tool(_name: &str, _args: &Value) -> Result<Value, String> {
    Err("local filesystem dispatch_tool is unavailable on wasm32".to_string())
}

#[cfg(not(target_arch = "wasm32"))]
pub fn dispatch_tool(name: &str, args: &Value) -> Result<Value, String> {
    let path = args
        .get("path")
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| "missing required argument: path".to_string())?;
    let str_arg = |k: &str| args.get(k).and_then(Value::as_str).unwrap_or("");
    let bool_arg = |k: &str| args.get(k).and_then(Value::as_bool).unwrap_or(false);
    let usize_arg = |k: &str| args.get(k).and_then(Value::as_u64).unwrap_or(0) as usize;

    match name {
        "sheet_inspect" => Ok(load_workbook_file(path)?.inspect(str_arg("detail"))),
        "sheet_query" => Ok(load_workbook_file(path)?.query(
            str_arg("sheet"),
            str_arg("search"),
            bool_arg("onlyFormulas"),
            bool_arg("onlyErrors"),
            usize_arg("limit"),
        )),
        "sheet_patch" => {
            let mut sdk = load_workbook_file(path)?;
            let ops = args
                .get("ops")
                .and_then(Value::as_array)
                .ok_or("missing ops array")?;
            let dry_run = bool_arg("dryRun");
            let (applied, diff) = sdk.apply(ops, dry_run)?;
            if !dry_run {
                let out = Some(str_arg("outPath")).filter(|s| !s.is_empty()).unwrap_or(path);
                save_workbook_file(out, &sdk)?;
            }
            Ok(json!({ "ok": true, "applied": applied, "dryRun": dry_run, "diff": diff }))
        }
        "sheet_verify" => Ok(load_workbook_file(path)?.verify()),

        "doc_inspect" => Ok(load_doc_file(path)?.inspect(str_arg("detail"))),
        "doc_query" => Ok(load_doc_file(path)?.query(str_arg("text"), str_arg("type"))),
        "doc_patch" => {
            let mut sdk = load_doc_file(path)?;
            let ops = args
                .get("ops")
                .and_then(Value::as_array)
                .ok_or("missing ops array")?;
            let dry_run = bool_arg("dryRun");
            let (applied, diff) = sdk.apply(ops, dry_run)?;
            if !dry_run {
                let out = Some(str_arg("outPath")).filter(|s| !s.is_empty()).unwrap_or(path);
                save_doc_file(out, &mut sdk)?;
            }
            Ok(json!({ "ok": true, "applied": applied, "dryRun": dry_run, "diff": diff }))
        }
        "doc_verify" => Ok(load_doc_file(path)?.verify()),

        "slides_inspect" => Ok(load_deck_file(path)?.inspect()),
        "slides_patch" => {
            let mut sdk = load_deck_file(path)?;
            let ops = args
                .get("ops")
                .and_then(Value::as_array)
                .ok_or("missing ops array")?;
            let dry_run = bool_arg("dryRun");
            let (applied, diff) = sdk.apply(ops, dry_run)?;
            if !dry_run {
                let out = Some(str_arg("outPath")).filter(|s| !s.is_empty()).unwrap_or(path);
                save_deck_file(out, &sdk)?;
            }
            Ok(json!({ "ok": true, "applied": applied, "dryRun": dry_run, "diff": diff }))
        }
        "slides_verify" => Ok(load_deck_file(path)?.verify()),
        "slides_render_svg" => {
            let svg = load_deck_file(path)?.render_slide_svg(usize_arg("slideIndex"))?;
            Ok(json!({ "svg": svg }))
        }

        "board_inspect" => Ok(load_board_file(path)?.inspect()),
        "board_verify" => Ok(load_board_file(path)?.verify()),
        "board_render_svg" => Ok(json!({ "svg": load_board_file(path)?.render_svg() })),

        "base_inspect" => Ok(load_base_file(path)?.inspect()),
        "base_query" => Ok(load_base_file(path)?.query(
            args.get("tableId").and_then(Value::as_u64),
            str_arg("search"),
            usize_arg("limit"),
        )),
        "base_patch" => {
            let mut sdk = load_base_file(path)?;
            let ops = args
                .get("ops")
                .and_then(Value::as_array)
                .ok_or("missing ops array")?;
            let dry_run = bool_arg("dryRun");
            let (applied, diff) = sdk.apply(ops, dry_run)?;
            if !dry_run {
                let out = Some(str_arg("outPath")).filter(|s| !s.is_empty()).unwrap_or(path);
                save_base_file(out, &sdk)?;
            }
            Ok(json!({ "ok": true, "applied": applied, "dryRun": dry_run, "diff": diff }))
        }
        "base_verify" => Ok(load_base_file(path)?.verify()),

        _ => Err(format!("unknown tool: {name}")),
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn load_workbook_file(path: &str) -> Result<WorkbookSdk, String> {
    let bytes = std::fs::read(path).map_err(|e| format!("read {path}: {e}"))?;
    if path.to_ascii_lowercase().ends_with(".csv") {
        let text = String::from_utf8(bytes).map_err(|e| e.to_string())?;
        WorkbookSdk::from_csv("Sheet1", &text)
    } else {
        WorkbookSdk::from_xlsx_bytes(&bytes)
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn save_workbook_file(path: &str, sdk: &WorkbookSdk) -> Result<(), String> {
    if path.to_ascii_lowercase().ends_with(".csv") {
        let csv = sdk.to_csv(0);
        std::fs::write(path, csv).map_err(|e| format!("write {path}: {e}"))
    } else {
        let bytes = sdk.to_xlsx_bytes()?;
        std::fs::write(path, bytes).map_err(|e| format!("write {path}: {e}"))
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn load_doc_file(path: &str) -> Result<DocumentSdk, String> {
    let bytes = std::fs::read(path).map_err(|e| format!("read {path}: {e}"))?;
    let lower = path.to_ascii_lowercase();
    if lower.ends_with(".docx") {
        DocumentSdk::from_docx_bytes(&bytes)
    } else if lower.ends_with(".html") || lower.ends_with(".htm") {
        let text = String::from_utf8(bytes).map_err(|e| e.to_string())?;
        DocumentSdk::from_html(&text)
    } else {
        let text = String::from_utf8(bytes).map_err(|e| e.to_string())?;
        DocumentSdk::from_markdown(&text)
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn save_doc_file(path: &str, sdk: &mut DocumentSdk) -> Result<(), String> {
    let lower = path.to_ascii_lowercase();
    if lower.ends_with(".docx") {
        let bytes = sdk.to_docx_bytes()?;
        std::fs::write(path, bytes).map_err(|e| format!("write {path}: {e}"))
    } else if lower.ends_with(".html") || lower.ends_with(".htm") {
        std::fs::write(path, sdk.to_html()).map_err(|e| format!("write {path}: {e}"))
    } else {
        std::fs::write(path, sdk.to_markdown()).map_err(|e| format!("write {path}: {e}"))
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn load_deck_file(path: &str) -> Result<PresentationSdk, String> {
    let bytes = std::fs::read(path).map_err(|e| format!("read {path}: {e}"))?;
    PresentationSdk::from_pptx_bytes(&bytes)
}

#[cfg(not(target_arch = "wasm32"))]
fn save_deck_file(path: &str, sdk: &PresentationSdk) -> Result<(), String> {
    let bytes = sdk.to_pptx_bytes()?;
    std::fs::write(path, bytes).map_err(|e| format!("write {path}: {e}"))
}

#[cfg(not(target_arch = "wasm32"))]
fn load_board_file(path: &str) -> Result<BoardSdk, String> {
    let bytes = std::fs::read(path).map_err(|e| format!("read {path}: {e}"))?;
    let lower = path.to_ascii_lowercase();
    if lower.ends_with(".xmind") {
        BoardSdk::from_xmind_bytes("Board", &bytes)
    } else if lower.ends_with(".mmd") || lower.ends_with(".mermaid") {
        let text = String::from_utf8(bytes).map_err(|e| e.to_string())?;
        Ok(BoardSdk::from_mermaid("Board", &text))
    } else {
        let text = String::from_utf8(bytes).map_err(|e| e.to_string())?;
        if let Ok(fg) = serde_json::from_str::<FlowGraph>(&text) {
            Ok(BoardSdk::from_flow_graph("Board", fg))
        } else {
            let wb: WhiteboardDoc = serde_json::from_str(&text).map_err(|e| e.to_string())?;
            Ok(BoardSdk::from_whiteboard(wb))
        }
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn load_base_file(path: &str) -> Result<BaseSdk, String> {
    let text = std::fs::read_to_string(path).map_err(|e| format!("read {path}: {e}"))?;
    if path.to_ascii_lowercase().ends_with(".csv") {
        BaseSdk::from_csv("Base", &text)
    } else {
        BaseSdk::from_json_str(&text)
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn save_base_file(path: &str, sdk: &BaseSdk) -> Result<(), String> {
    if path.to_ascii_lowercase().ends_with(".csv") {
        std::fs::write(path, sdk.to_csv(None)).map_err(|e| format!("write {path}: {e}"))
    } else {
        let text = serde_json::to_string_pretty(&sdk.snapshot).map_err(|e| e.to_string())?;
        std::fs::write(path, text).map_err(|e| format!("write {path}: {e}"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn document_sdk_roundtrip_and_tools() {
        assert_eq!(list_local_tools().len(), 19);

        let mut doc = DocumentSdk::from_markdown("# Title\n\nHello OpenLark world.\n").unwrap();
        assert_eq!(doc.outline().len(), 1);
        assert_eq!(doc.outline()[0].level, 1);
        assert_eq!(doc.replace_text("OpenLark", "Rust", true).unwrap(), 1);
        let md = doc.to_markdown();
        assert!(md.contains("Rust"));
        let docx = doc.to_docx_bytes().unwrap();
        assert!(!docx.is_empty());
        let mut doc2 = DocumentSdk::from_docx_bytes(&docx).unwrap();
        assert!(doc2.verify()["ok"].as_bool().unwrap());
    }

    #[test]
    fn workbook_slides_board_base_sdks_work() {
        let wb = WorkbookSdk::from_csv("Sales", "Item,Qty,Price,Total\nPro,2,100,=B2*C2\n").unwrap();
        assert_eq!(wb.inspect("summary")["totalFormulas"].as_u64(), Some(1));
        assert_eq!(wb.verify()["ok"].as_bool(), Some(true));
        let xlsx = wb.to_xlsx_bytes().unwrap();
        let wb2 = WorkbookSdk::from_xlsx_bytes(&xlsx).unwrap();
        assert_eq!(wb2.workbook.sheets[0].cells.len(), 8);

        let mut deck = PresentationSdk::from_deck(SlideDeck {
            doc_id: 1,
            title: "Demo".into(),
            revision: 1,
            pages: vec![SlidePage {
                id: 1,
                title: "Slide 1".into(),
                subtitle: "Sub".into(),
                bullets: vec!["Point A".into()],
                accent_hex: "#1456F0".into(),
                notes: "".into(),
                elements: vec![],
            }],
        });
        let pptx = deck.to_pptx_bytes().unwrap();
        let deck2 = PresentationSdk::from_pptx_bytes(&pptx).unwrap();
        assert_eq!(deck2.deck.pages.len(), 1);
        let svg = deck.render_slide_svg(0).unwrap();
        assert!(svg.contains("<svg"));
        let (applied, _) = deck
            .apply(&[json!({"op":"addSlide","title":"Slide 2","bullets":["X"]})], false)
            .unwrap();
        assert_eq!(applied, 1);

        let mut board = BoardSdk::from_mermaid("Flow", "flowchart LR\nA[Start] --> B[End]");
        board.auto_layout(FlowDirection::Lr);
        assert!(board.verify()["ok"].as_bool().unwrap());
        assert!(board.render_svg().contains("<svg"));

        let base = BaseSdk::from_csv("Tasks", "Name,Days\nAlpha,3\n").unwrap();
        assert_eq!(base.verify()["ok"].as_bool(), Some(true));
        assert_eq!(base.query(None, "Alpha", 10)["total"].as_u64(), Some(1));
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn dispatch_tool_handles_local_files() {
        let dir = std::env::temp_dir().join(format!("openlark_sdk_test_{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();

        let md_path = dir.join("note.md");
        std::fs::write(&md_path, "# Spec\n\nAlpha beta\n").unwrap();
        let res = dispatch_tool(
            "doc_patch",
            &json!({
                "path": md_path.to_str().unwrap(),
                "ops": [{ "op": "replaceText", "find": "Alpha", "replace": "Omega" }],
            }),
        )
        .unwrap();
        assert_eq!(res["applied"], 1);
        let inspect = dispatch_tool("doc_inspect", &json!({"path": md_path.to_str().unwrap()})).unwrap();
        assert_eq!(inspect["outline"][0]["text"], "Spec");

        let _ = std::fs::remove_dir_all(&dir);
    }
}
