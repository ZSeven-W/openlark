//! Bridges the Office readers to editable workspace structures.
use super::convert::{Content, Converted};
use super::*;
use openlark_ooxml::{
    docx::*,
    markdown::{parse_markdown, to_markdown},
    pptx::*,
    xlsx::*,
};

pub(super) fn preflight(data: &[u8]) -> Result<(), String> {
    let parts =
        openlark_ooxml::zip::list_zip_with_limit(data, MAX_FILES).map_err(|e| e.to_string())?;
    let mut bytes = 0usize;
    for p in parts {
        bytes = bytes
            .checked_add(p.size as usize)
            .ok_or("Invalid Office package")?;
        if bytes > MAX_ARCHIVE {
            return Err("Office package expands beyond 64 MiB".into());
        }
        if p.name.ends_with("vbaProject.bin") {
            return Err("Embedded macros are not supported".into());
        }
    }
    Ok(())
}

fn image(dest: &mut Converted, bytes: Vec<u8>) -> Result<String, String> {
    let Some((mime, w, h)) = inspect_image_info(&bytes) else {
        return Err("Unsupported embedded image".into());
    };
    if bytes.len() > MAX_FILE || w == 0 || h == 0 || u64::from(w) * u64::from(h) > 32_000_000 {
        return Err("Image exceeds safe display size".into());
    }
    let dir = split(&dest.origin.path).0;
    let path = format!(
        "media/{}.{}",
        hash(&bytes),
        mime.trim_start_matches("image/")
    );
    let full = if dir.is_empty() {
        path.clone()
    } else {
        format!("{dir}/{path}")
    };
    if !dest.assets.iter().any(|a| a.path == full) {
        dest.assets.push(SourceFile {
            path: full,
            data: bytes,
        });
    }
    Ok(path)
}

pub(super) fn word(bytes: &[u8], dest: &mut Converted) -> Result<Content, String> {
    let mut doc = parse_docx_with_options(bytes, DocxImportOptions { load_images: true })
        .map_err(|e| e.to_string())?;
    dest.warnings.extend(doc.warnings);
    if !doc.comments.is_empty()
        || !doc.footnotes.is_empty()
        || doc.header_text.is_some()
        || doc.footer_text.is_some()
    {
        dest.warnings
            .push("Comments, footnotes and page headers are omitted".into());
    }
    for b in &mut doc.blocks {
        if b.kind != "image" {
            continue;
        }
        if let Some(img) = b
            .props
            .get("importImageId")
            .and_then(|id| doc.images.get(id))
        {
            match image(dest, img.data.clone()) {
                Ok(path) => {
                    b.props.insert("url".into(), path);
                }
                Err(error) => {
                    dest.warnings.push(error);
                }
            }
        }
    }
    let tables = doc.blocks.iter().filter(|b| b.kind == "table").count();
    dest.sample = format!(
        "{} blocks · {tables} tables · {} images",
        doc.blocks.len(),
        dest.assets.len()
    );
    if doc.blocks.is_empty() {
        return Err("No editable content in Word document".into());
    }
    Ok(Content::Note(to_markdown(&doc.blocks)))
}

pub(super) fn document_bytes(
    snapshot: &WorkspaceSnapshot,
    doc: &DocContent,
    warnings: &mut Vec<String>,
) -> Result<Vec<u8>, String> {
    let mut blocks = parse_markdown(&doc.markdown);
    let mut opts = DocxExportOptions::default();
    for b in &mut blocks {
        if b.kind != "image" {
            continue;
        }
        let Some(bytes) = b
            .props
            .get("url")
            .and_then(|url| resource(snapshot, doc.doc_id, url))
        else {
            warnings.push("Image unavailable for DOCX embedding".into());
            continue;
        };
        if let Some((mime, w, h)) = inspect_image_info(&bytes) {
            let id = hash(&bytes);
            b.props.insert("fileId".into(), id.clone());
            opts.images.insert(
                id,
                DocxImage {
                    data: bytes,
                    content_type: mime,
                    width: w,
                    height: h,
                },
            );
        } else {
            warnings.push("Image format cannot be embedded in DOCX".into());
        }
    }
    build_docx_with_options(&blocks, &opts).map_err(|e| e.to_string())
}

pub(super) fn workbook(bytes: &[u8], dest: &mut Converted) -> Result<Content, String> {
    let read = read_xlsx(bytes).map_err(|e| e.to_string())?;
    dest.warnings.extend(read.warnings);
    if read.workbook.sheets.is_empty() {
        return Err("No worksheets".into());
    }
    let mut engine = crate::formula::FormulaEngine::new();
    let mut sheets = vec![];
    for def in read.workbook.defined_names {
        let _ = engine.define_name(&def.name, &def.reference);
        dest.warnings
            .push(format!("Defined name {} is not persistent", def.name));
    }
    for (idx, sheet) in read.workbook.sheets.into_iter().enumerate() {
        let mut ws = Worksheet {
            id: idx as u64 + 1,
            title: sheet.name,
            cols: 1,
            rows: 1,
            cells: vec![],
        };
        engine.ensure_sheet(&ws.title);
        if !sheet.merges.is_empty() || !sheet.comments.is_empty() || !sheet.hyperlinks.is_empty() {
            dest.warnings.push(format!(
                "{}: merged cells, comments or links simplified",
                ws.title
            ));
        }
        let mut styled = false;
        for cell in sheet.cells {
            let row = cell.row as usize;
            let col = cell.col as usize;
            ws.rows = ws.rows.max(row + 1);
            ws.cols = ws.cols.max(col + 1);
            let formula = cell.formula.is_some();
            let raw = if let Some(f) = cell.formula {
                format!("={}", f.trim_start_matches('='))
            } else {
                match cell.value {
                    Some(XlsxScalar::String(v)) if v.trim_start().starts_with('=') => {
                        format!("'{v}")
                    }
                    Some(XlsxScalar::String(v)) => v,
                    Some(XlsxScalar::Number(v)) => v.to_string(),
                    Some(XlsxScalar::Boolean(v)) => v.to_string().to_ascii_uppercase(),
                    Some(XlsxScalar::Error(e)) => e.error,
                    None => continue,
                }
            };
            styled |= cell.style.is_some();
            if raw.is_empty() {
                continue;
            }
            engine.set_cell(&ws.title, row, col, raw.clone());
            ws.cells.push(SheetCell {
                a1: format!("{}{}", col_index_to_letters(col), row + 1),
                row,
                col,
                computed: if formula { String::new() } else { raw.clone() },
                raw,
            });
        }
        if styled {
            dest.warnings.push(format!(
                "{}: imported values and formulas without cell styling",
                ws.title
            ));
        }
        sheets.push(ws);
    }
    engine.recalculate_all();
    for ws in &mut sheets {
        let title = ws.title.clone();
        engine.sync_to_worksheet(&title, ws);
        for c in &mut ws.cells {
            if !c.raw.starts_with('=') {
                c.computed = c.raw.clone();
            } else if c.computed.starts_with('#') {
                dest.warnings
                    .push(format!("{title}!{}: {}", c.a1, c.computed));
            }
        }
    }
    dest.sample = format!(
        "{} sheets · {} cells",
        sheets.len(),
        sheets.iter().map(|x| x.cells.len()).sum::<usize>()
    );
    Ok(Content::Sheet(SheetWorkbook {
        doc_id: 0,
        title: String::new(),
        revision: 1,
        sheets,
    }))
}

pub(super) fn spreadsheet_bytes(
    book: &SheetWorkbook,
    text: Option<&BTreeSet<usize>>,
) -> Result<Vec<u8>, String> {
    let mut workbook = XlsxWorkbook::default();
    for ws in &book.sheets {
        let mut sheet = XlsxSheet {
            name: ws.title.clone(),
            ..Default::default()
        };
        for cell in &ws.cells {
            let (r, c) = (cell.row as u32, cell.col as u32);
            let s = &cell.raw;
            sheet.cells.push(
                if text.is_some_and(|t| t.contains(&cell.col))
                    || (s.len() > 1 && s.starts_with('0') && !s.starts_with("0."))
                    || s.len() > 15 && s.bytes().all(|b| b.is_ascii_digit())
                {
                    XlsxCell::string(r, c, s)
                } else if s.starts_with('=') {
                    // Do not leak a stale calculated value, recalculate on opening.
                    XlsxCell::formula(r, c, s, None)
                } else if let Some(n) = s.parse::<f64>().ok().filter(|v| v.is_finite()) {
                    XlsxCell::number(r, c, n)
                } else {
                    XlsxCell::string(r, c, s)
                },
            );
        }
        workbook.sheets.push(sheet);
    }
    write_xlsx(&workbook).map_err(|e| e.to_string())
}

pub(super) fn slides(data: &[u8], dest: &mut Converted) -> Result<Content, String> {
    let parsed = parse_pptx_to_slides(data).map_err(|e| e.to_string())?;
    dest.warnings.extend(parsed.warnings);
    let mut pages = Vec::new();
    let mut eid = 0;
    for (index, page) in parsed.pages.into_iter().enumerate() {
        if page.hidden {
            dest.warnings
                .push(format!("Hidden slide {} omitted", index + 1));
            continue;
        }
        let mut elements = Vec::new();
        for shape in page.shapes {
            let mut body = shape.text.unwrap_or_default();
            let mut rows = vec![];
            let mut bars = vec![];
            let kind = match shape.kind {
                SlideShapeKind::Image => {
                    let Some(m) = shape.media_id.and_then(|id| parsed.media.get(&id)) else {
                        dest.warnings
                            .push(format!("Slide {}: external image not fetched", index + 1));
                        continue;
                    };
                    match image(dest, m.data.clone()) {
                        Ok(path) => body = path,
                        Err(error) => {
                            dest.warnings.push(error);
                            continue;
                        }
                    }
                    "image".to_string()
                }
                SlideShapeKind::Table => {
                    rows = shape.table.unwrap_or_default().rows;
                    "table".into()
                }
                SlideShapeKind::Chart => {
                    if let Some(chart) = shape.chart {
                        if let Some(series) = chart.series.first() {
                            bars = chart
                                .categories
                                .into_iter()
                                .zip(series.values.iter().map(|v| *v as u32))
                                .collect();
                        }
                    }
                    dest.warnings.push(format!(
                        "Slide {}: chart reduced to first numeric series",
                        index + 1
                    ));
                    "chart".into()
                }
                SlideShapeKind::Video | SlideShapeKind::Audio => {
                    dest.warnings
                        .push(format!("Slide {}: media playback omitted", index + 1));
                    continue;
                }
                SlideShapeKind::Text => "textbox".to_string(),
                other => format!(
                    "shape:{}",
                    serde_json::to_value(other)
                        .ok()
                        .and_then(|v| v.as_str().map(str::to_owned))
                        .unwrap_or_else(|| "rectangle".into())
                ),
            };
            eid += 1;
            let scale = |v: f64| (v.clamp(0., 100.) * 10.).round() as i32;
            elements.push(SlideElement {
                id: eid,
                kind,
                title: String::new(),
                body,
                x: scale(shape.x),
                y: scale(shape.y),
                w: scale(shape.width.unwrap_or(25.)),
                h: scale(shape.height.unwrap_or(15.)),
                accent_hex: shape.color,
                rows,
                bars,
            });
        }
        if !page.notes.is_empty() {
            dest.warnings
                .push(format!("Slide {}: presenter notes omitted", index + 1));
        }
        pages.push(SlidePage {
            id: index as u64 + 1,
            title: page.title,
            bullets: page.body.lines().map(String::from).collect(),
            subtitle: String::new(),
            accent_hex: "#245BEC".into(),
            notes: String::new(),
            elements,
        });
    }
    if pages.is_empty() {
        return Err("No editable slides".into());
    }
    dest.sample = format!("{} slides · {eid} objects", pages.len());
    Ok(Content::Slides(SlideDeck {
        doc_id: 0,
        title: String::new(),
        revision: 1,
        pages,
    }))
}

/// Export live slide objects only. Never include hidden originals or speaker notes.
pub fn presentation_bytes(
    s: &WorkspaceSnapshot,
    deck: &SlideDeck,
    warnings: &mut Vec<String>,
) -> Result<Vec<u8>, String> {
    let mut pages = vec![];
    let mut opts = ExportPptxOptions::default();
    for (idx, page) in deck.pages.iter().enumerate() {
        let mut p = PptxSlide {
            title: page.title.clone(),
            body: std::iter::once(page.subtitle.as_str())
                .chain(page.bullets.iter().map(String::as_str))
                .filter(|l| !l.is_empty())
                .collect::<Vec<_>>()
                .join("\n"),
            ..Default::default()
        };
        for e in &page.elements {
            let mut shape = SlideShape {
                id: e.id.to_string(),
                x: e.x as f64 / 10.,
                y: e.y as f64 / 10.,
                width: Some(e.w as f64 / 10.),
                height: Some(e.h as f64 / 10.),
                text: Some(e.body.clone()),
                color: e.accent_hex.clone(),
                ..Default::default()
            };
            shape.kind = match e.kind.as_str() {
                "image" => {
                    let Some(data) = resource(s, deck.doc_id, &e.body) else {
                        warnings.push(format!("Slide {}: missing picture", idx + 1));
                        continue;
                    };
                    let Some((mime, _, _)) = inspect_image_info(&data) else {
                        warnings.push(format!("Slide {}: unsupported picture", idx + 1));
                        continue;
                    };
                    let id = hash(&data);
                    opts.media.insert(
                        id.clone(),
                        SlideMediaAsset {
                            id: id.clone(),
                            mime_type: mime.into(),
                            data,
                            name: None,
                        },
                    );
                    shape.text = None;
                    shape.media_id = Some(id);
                    SlideShapeKind::Image
                }
                "table" => {
                    shape.table = Some(SlideTableData {
                        rows: e.rows.clone(),
                        ..Default::default()
                    });
                    SlideShapeKind::Table
                }
                "chart" => {
                    shape.chart = Some(SlideChartData {
                        categories: e.bars.iter().map(|(label, _)| label.clone()).collect(),
                        series: vec![SlideChartSeries {
                            name: e.title.clone(),
                            values: e.bars.iter().map(|(_, v)| *v as f64).collect(),
                            color: Some(e.accent_hex.clone()),
                        }],
                        ..Default::default()
                    });
                    SlideShapeKind::Chart
                }
                "text" | "textbox" => SlideShapeKind::Text,
                other => serde_json::from_value(serde_json::Value::String(
                    other.trim_start_matches("shape:").into(),
                ))
                .unwrap_or_default(),
            };
            p.shapes.push(shape);
        }
        pages.push(p);
    }
    export_slides_to_pptx_with_options(&pages, &opts).map_err(|e| e.to_string())
}
