use super::*;
use openlark_ooxml::{
    csv::{format_csv, format_csv_with_options, CsvOptions, LineEnding},
    zip::{create_zip, ZipEntryInput},
};

#[derive(Clone, Debug, Default)]
pub struct ExportOptions {
    /// Also produce DOCX and XLSX (native Markdown/CSV remain readable offline).
    pub office: bool,
    /// Individual unlinked assets must be explicitly selected.
    pub attachments: Vec<String>,
}

pub struct ExportReport {
    pub bytes: Vec<u8>,
    pub names: Vec<String>,
    pub warnings: Vec<String>,
}

pub(super) fn referenced(
    s: &WorkspaceSnapshot,
    catalog: &Catalog,
    ids: &BTreeSet<u64>,
) -> BTreeSet<String> {
    let mut included = BTreeSet::new();
    let links=regex::Regex::new(r#"(?m)!?\[[^\]\n]*\]\((?:<([^>\n]+)>|([^\s)]+))|!\[\[([^\]|\n]+)|^\[[^\]\n]+\]:[ \t]*(?:<([^>\n]+)>|([^\s\n]+))"#).unwrap();
    for doc in &s.doc_contents {
        if !ids.contains(&doc.doc_id) {
            continue;
        }
        let Some(origin) = catalog.items.get(&doc.doc_id) else {
            continue;
        };
        for link in links.captures_iter(&doc.markdown) {
            if let Some(href) = link.iter().skip(1).flatten().next() {
                let Some(target) = resolve_path(&origin.path, href.as_str()) else {
                    continue;
                };
                if catalog.assets.contains_key(&target) {
                    included.insert(target);
                } else if link.get(3).is_some() && catalog.assets.contains_key(href.as_str()) {
                    included.insert(href.as_str().into());
                }
            }
        }
    }
    for deck in &s.slides {
        if !ids.contains(&deck.doc_id) {
            continue;
        }
        let Some(origin) = catalog.items.get(&deck.doc_id) else {
            continue;
        };
        for e in deck
            .pages
            .iter()
            .flat_map(|p| p.elements.iter())
            .filter(|e| e.kind == "image")
        {
            if let Some(path) = resolve_path(&origin.path, &e.body) {
                if catalog.assets.contains_key(&path) {
                    included.insert(path);
                }
            }
        }
    }
    included
}

fn safe_value(value: &str) -> String {
    let t = value.trim_start();
    if t.starts_with(['=', '+', '@', '-']) && t.parse::<f64>().is_err() {
        format!("'{value}")
    } else {
        value.into()
    }
}

fn delimited(
    sheet: &Worksheet,
    dialect: Option<&convert::Dialect>,
    warnings: &mut Vec<String>,
) -> Result<Vec<u8>, String> {
    let rows = sheet
        .cells
        .iter()
        .map(|c| c.row.saturating_add(1))
        .max()
        .unwrap_or(1)
        .max(sheet.rows);
    let cols = sheet
        .cells
        .iter()
        .map(|c| c.col.saturating_add(1))
        .max()
        .unwrap_or(1)
        .max(sheet.cols);
    if rows.saturating_mul(cols) > 2_000_000 {
        return Err("Sparse worksheet too large for CSV; use XLSX".into());
    }
    let mut matrix = vec![vec![String::new(); cols]; rows];
    let mut formulas = false;
    for c in &sheet.cells {
        let value = if c.raw.starts_with('=') {
            formulas = true;
            &c.computed
        } else {
            &c.raw
        };
        matrix[c.row][c.col] = safe_value(value);
    }
    if formulas {
        warnings.push(format!("{}: CSV contains calculated values", sheet.title));
    }
    let opts = CsvOptions {
        delimiter: dialect
            .map(|d| d.delimiter)
            .filter(|d| matches!(d, ',' | ';' | '\t' | '|'))
            .unwrap_or(','),
        line_ending: if dialect.is_some_and(|d| d.crlf) {
            LineEnding::Crlf
        } else {
            LineEnding::Lf
        },
    };
    let mut data = format_csv_with_options(&matrix, opts);
    if let Some(d) = dialect {
        if d.terminated {
            data.push_str(opts.line_ending.as_str());
        }
        if d.bom {
            data.insert(0, '\u{feff}');
        }
        match d.encoding.as_str() {
            "UTF-16LE" | "UTF-16BE" => {
                let le = d.encoding == "UTF-16LE";
                return Ok(data
                    .encode_utf16()
                    .flat_map(|v| if le { v.to_le_bytes() } else { v.to_be_bytes() })
                    .collect());
            }
            "UTF-8" => {}
            other => {
                if let Some(codec) = encoding_rs::Encoding::for_label(other.as_bytes()) {
                    let (bytes, _, errors) = codec.encode(&data);
                    if !errors {
                        return Ok(bytes.into_owned());
                    }
                }
                warnings.push("Characters outside original encoding: exported UTF-8".into());
            }
        }
    }
    Ok(data.into_bytes())
}

fn csv_base(base: &BaseTable) -> Vec<u8> {
    let mut rows = vec![vec![
        "Title".to_owned(),
        "Owner".into(),
        "Due".into(),
        "Done".into(),
        "Priority".into(),
        "Progress".into(),
    ]];
    for r in &base.records {
        rows.push(vec![
            safe_value(&r.title),
            safe_value(&r.owner),
            safe_value(&r.due_date),
            r.done.to_string(),
            safe_value(&r.priority),
            r.progress.to_string(),
        ]);
    }
    format_csv(&rows).into_bytes()
}

#[derive(Default)]
struct Files {
    list: Vec<ZipEntryInput>,
    names: BTreeSet<String>,
    total: usize,
}

impl Files {
    fn add(&mut self, name: String, data: Vec<u8>) -> Result<(), String> {
        if !files::safe(&name) {
            return Err(format!("Rename this unsafe path before export: {name}"));
        }
        if !self.names.insert(name.to_lowercase()) {
            return Err(format!("Conflicting paths: {name}"));
        }
        self.total = self
            .total
            .checked_add(data.len())
            .ok_or("Export too large")?;
        if self.list.len() >= MAX_FILES || self.total > MAX_ARCHIVE {
            return Err("Export in groups of 64 MiB or less".into());
        }
        self.list.push(ZipEntryInput::new(name, data));
        Ok(())
    }
}

fn selection(s: &WorkspaceSnapshot, ids: &[u64]) -> BTreeSet<u64> {
    let mut selected: BTreeSet<_> = ids.iter().copied().collect();
    loop {
        let old = selected.len();
        for d in &s.docs {
            if !d.trashed && d.parent_id.is_some_and(|id| selected.contains(&id)) {
                selected.insert(d.id);
            }
        }
        if old == selected.len() {
            break;
        }
    }
    selected.retain(|id| !crate::project::path(s, *id).is_empty());
    selected
}

pub fn export_with_report(
    s: &WorkspaceSnapshot,
    doc_ids: &[u64],
    opts: &ExportOptions,
) -> Result<ExportReport, String> {
    let selected = selection(s, doc_ids);
    let catalog = Catalog::read(s)?;
    let mut warnings = vec![];
    let mut out = Files::default();
    for d in s
        .docs
        .iter()
        .filter(|d| selected.contains(&d.id) && !d.trashed && d.kind != "folder")
    {
        let path = crate::project::path(s, d.id);
        let origin = catalog.items.get(&d.id);
        if let Some(note) = s.doc_contents.iter().find(|x| x.doc_id == d.id) {
            let base = path.ends_with(".base");
            let suffix = origin
                .map(|v| ext(&v.path))
                .filter(|v| matches!(v.as_str(), "txt" | "markdown"))
                .unwrap_or("md".into());
            let name = if base || path.ends_with(".md") {
                path.clone()
            } else {
                format!("{path}.{suffix}")
            };
            out.add(name, note.markdown.as_bytes().to_vec())?;
            if opts.office && !base {
                out.add(
                    format!("{path}.docx"),
                    office::document_bytes(s, note, &mut warnings)?,
                )?;
            }
        } else if let Some(book) = s.sheets.iter().find(|x| x.doc_id == d.id) {
            let dialect = origin.and_then(|o| o.csv.as_ref());
            if opts.office || book.sheets.len() > 1 {
                out.add(
                    format!("{path}.xlsx"),
                    office::spreadsheet_bytes(book, dialect.map(|d| &d.text_columns))?,
                )?;
            }
            for (i, ws) in book.sheets.iter().enumerate() {
                let name = if book.sheets.len() > 1 {
                    format!("{path}/{}-{}.csv", i + 1, ws.title)
                } else if dialect.is_some_and(|v| v.delimiter == '\t') {
                    format!("{path}.tsv")
                } else {
                    format!("{path}.csv")
                };
                match delimited(ws, dialect, &mut warnings) {
                    Ok(bytes) => out.add(name, bytes)?,
                    Err(e) if opts.office || book.sheets.len() > 1 => {
                        warnings.push(format!("{name}: {e}"))
                    }
                    Err(e) => return Err(e),
                }
            }
        } else if let Some(board) = s.boards.iter().find(|x| x.doc_id == d.id) {
            let (canvas, notes) = crate::knowledge::canvas::export_canvas(
                board,
                origin.and_then(|o| o.canvas.as_deref()),
            )?;
            out.add(format!("{path}.canvas"), canvas.into_bytes())?;
            warnings.extend(notes);
        } else if let Some(deck) = s.slides.iter().find(|x| x.doc_id == d.id) {
            let bytes = presentation_bytes(s, deck, &mut warnings)?;
            out.add(format!("{path}.pptx"), bytes)?;
        } else if let Some(base) = s.bases.iter().find(|x| x.doc_id == d.id) {
            out.add(format!("{path}.csv"), csv_base(base))?;
            warnings.push(format!(
                "{path}: active records only, views and relations omitted"
            ));
        } else {
            warnings.push(format!("{path}: no portable format"));
        }
    }
    let mut assets = referenced(s, &catalog, &selected);
    for name in &opts.attachments {
        assets.insert(name.clone());
    }
    for name in assets {
        let digest = catalog.assets.get(&name).ok_or("Missing attachment")?;
        let data = catalog
            .blobs
            .get(digest)
            .ok_or("Missing attachment bytes")?;
        let bytes = STANDARD.decode(data).map_err(|_| "Unreadable attachment")?;
        if hash(&bytes) != *digest || bytes.len() > MAX_FILE {
            return Err(format!("Attachment mismatch: {name}"));
        }
        out.add(name, bytes)?;
    }
    if out.list.is_empty() {
        return Err("Select documents or attachments to export".into());
    }
    let names = out.list.iter().map(|r| r.name.clone()).collect();
    if !warnings.is_empty() {
        out.add(
            "OpenLark-export-report.txt".into(),
            warnings.join("\n").into_bytes(),
        )?;
    }
    let bytes = create_zip(&out.list).map_err(|e| e.to_string())?;
    Ok(ExportReport {
        bytes,
        names,
        warnings,
    })
}
pub fn export_zip(
    s: &WorkspaceSnapshot,
    doc_ids: &[u64],
    opts: &ExportOptions,
) -> Result<Vec<u8>, String> {
    export_with_report(s, doc_ids, opts).map(|v| v.bytes)
}
