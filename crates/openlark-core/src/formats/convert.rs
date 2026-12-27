use super::*;
use crate::knowledge::{bases, canvas};
use openlark_ooxml::csv::{infer_column_types, parse_csv_with_options, ColumnType, CsvOptions};

/// Overrides apply to all delimited files in a batch. Columns are zero-based.
#[derive(Clone, Debug, Default)]
pub struct ImportOptions {
    pub encoding: Option<String>,
    pub delimiter: Option<char>,
    pub text_columns: BTreeSet<usize>,
    /// Remaining account space, supplied by hosts when available.
    pub remaining_bytes: Option<u64>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub(super) struct Dialect {
    pub encoding: String,
    pub bom: bool,
    pub crlf: bool,
    pub terminated: bool,
    pub delimiter: char,
    pub text_columns: BTreeSet<usize>,
}

#[derive(Clone, Debug)]
pub struct ColumnPreview {
    pub name: String,
    pub kind: ColumnType,
    pub sample: String,
}

#[derive(Clone, Debug)]
pub(super) enum Content {
    Note(String),
    Sheet(SheetWorkbook),
    Slides(SlideDeck),
    Board(WhiteboardDoc),
    Asset,
}

impl Content {
    pub(super) fn kind(&self) -> &'static str {
        match self {
            Self::Note(_) => "doc",
            Self::Sheet(_) => "sheet",
            Self::Slides(_) => "slides",
            Self::Board(_) => "board",
            Self::Asset => "attachment",
        }
    }
}

#[derive(Clone, Debug)]
pub(super) struct Converted {
    pub content: Content,
    pub origin: Origin,
    pub assets: Vec<SourceFile>,
    pub warnings: Vec<String>,
    pub columns: Vec<ColumnPreview>,
    pub sample: String,
}

fn decode(data: &[u8], encoding: Option<&str>) -> Result<(String, &'static str, bool), String> {
    let bom = encoding_rs::Encoding::for_bom(data);
    let codec = if let Some(name) = encoding {
        encoding_rs::Encoding::for_label(name.as_bytes()).ok_or("Unknown character encoding")?
    } else {
        bom.map(|x| x.0).unwrap_or(encoding_rs::UTF_8)
    };
    let (text, error) = codec.decode_with_bom_removal(data);
    if error || text.contains('\0') {
        return Err(format!(
            "Cannot decode {} without losing data",
            codec.name()
        ));
    }
    Ok((text.into_owned(), codec.name(), bom.is_some()))
}

fn convert_table(
    file: &SourceFile,
    opts: &ImportOptions,
    dest: &mut Converted,
) -> Result<Content, String> {
    let (text, encoding, bom) = decode(&file.data, opts.encoding.as_deref())?;
    let delimiter = opts.delimiter.unwrap_or_else(|| {
        if ext(&file.path) == "tsv" {
            return '\t';
        }
        let first = text.lines().next().unwrap_or_default();
        let mut scores = [(',', 0), ('\t', 0), (';', 0), ('|', 0)];
        let mut quote = false;
        for c in first.chars() {
            if c == '"' {
                quote = !quote;
            }
            if !quote {
                for (key, count) in &mut scores {
                    if *key == c {
                        *count += 1;
                    }
                }
            }
        }
        scores
            .into_iter()
            .filter(|(_, n)| *n > 0)
            .max_by_key(|(_, n)| *n)
            .map(|x| x.0)
            .unwrap_or(',')
    });
    if !matches!(delimiter, ',' | '\t' | ';' | '|') {
        return Err("Unsupported delimiter".into());
    }
    // Bound the number of allocated strings before materializing the table.
    let mut quotes = false;
    let mut fields = 1;
    for c in text.chars() {
        if c == '"' {
            quotes = !quotes
        }
        if !quotes && (c == delimiter || c == '\n' || c == '\r') {
            fields += 1;
            if fields > 500_000 {
                return Err("Split tables larger than 500,000 fields".into());
            }
        }
    }
    if quotes {
        return Err("Unclosed quoted field".into());
    }
    let rows = parse_csv_with_options(
        &text,
        CsvOptions {
            delimiter,
            ..Default::default()
        },
    );
    let cols = rows.iter().map(Vec::len).max().unwrap_or(0);
    if cols == 0 || cols > 16384 {
        return Err("Invalid column count".into());
    }
    let inferred = infer_column_types(&rows, true);
    let mut text_columns = opts.text_columns.clone();
    let mut cells = Vec::new();
    for (row, values) in rows.iter().enumerate() {
        for (col, val) in values.iter().enumerate() {
            if val.is_empty() {
                continue;
            }
            if val.chars().all(|c| c.is_ascii_digit())
                && (val.len() > 15 || (val.len() > 1 && val.starts_with('0')))
            {
                text_columns.insert(col);
            }
            // CSV fields are data. Only XLSX cells with an explicit formula are executable.
            let raw = if val.trim_start().starts_with('=') {
                format!("'{val}")
            } else {
                val.clone()
            };
            cells.push(SheetCell {
                a1: format!("{}{}", col_index_to_letters(col), row + 1),
                row,
                col,
                raw,
                computed: val.clone(),
            });
        }
    }
    dest.columns = (0..cols)
        .map(|i| ColumnPreview {
            name: rows[0].get(i).cloned().unwrap_or_default(),
            kind: if text_columns.contains(&i) {
                ColumnType::Text
            } else {
                inferred.get(i).copied().unwrap_or(ColumnType::Text)
            },
            sample: rows
                .get(1)
                .and_then(|r| r.get(i))
                .map(|v| v.chars().take(64).collect())
                .unwrap_or_default(),
        })
        .collect();
    dest.origin.csv = Some(Dialect {
        encoding: encoding.into(),
        delimiter,
        bom,
        crlf: text.contains("\r\n"),
        terminated: text.ends_with(['\n', '\r']),
        text_columns,
    });
    dest.sample = format!(
        "{} · {} · {} × {}",
        encoding,
        if delimiter == '\t' {
            "TAB".into()
        } else {
            delimiter.to_string()
        },
        rows.len(),
        cols
    );
    Ok(Content::Sheet(SheetWorkbook {
        doc_id: 0,
        title: String::new(),
        revision: 1,
        sheets: vec![Worksheet {
            id: 1,
            title: "Sheet1".into(),
            rows: rows.len(),
            cols,
            cells,
        }],
    }))
}

pub(super) fn convert(file: &SourceFile, opts: &ImportOptions) -> Result<Converted, String> {
    let mut dest = Converted {
        content: Content::Asset,
        origin: Origin {
            path: file.path.clone(),
            digest: hash(&file.data),
            ..Default::default()
        },
        warnings: vec![],
        columns: vec![],
        assets: vec![],
        sample: String::new(),
    };
    if file.data.len() > MAX_FILE {
        return Err("File exceeds 20 MiB".into());
    }
    let kind = ext(&file.path);
    if matches!(kind.as_str(), "xlsx" | "pptx" | "docx") {
        office::preflight(&file.data)?;
    }
    dest.content = match kind.as_str() {
        "csv" | "tsv" => convert_table(file, opts, &mut dest)?,
        "docx" => office::word(&file.data, &mut dest)?,
        "pptx" => office::slides(&file.data, &mut dest)?,
        "xlsx" => office::workbook(&file.data, &mut dest)?,
        "md" | "markdown" | "txt" | "base" | "canvas" => {
            let (text, _, _) = decode(&file.data, None)?;
            dest.sample = text
                .lines()
                .find(|s| !s.is_empty())
                .unwrap_or_default()
                .chars()
                .take(96)
                .collect();
            if kind == "canvas" {
                let (board, warnings) = canvas::import_canvas(&text, 0, split(&file.path).1)?;
                dest.warnings.extend(warnings);
                dest.origin.canvas = Some(canvas::metadata(&text)?);
                Content::Board(board)
            } else {
                if kind == "base" {
                    match bases::parse_base(&text) {
                        Ok(base) => dest.warnings.extend(base.warnings),
                        Err(error) => dest
                            .warnings
                            .push(format!("Source preserved, no view: {error}")),
                    }
                }
                // Keep the live Markdown source intact, never a stale shadow copy.
                Content::Note(text)
            }
        }
        "png" | "jpg" | "jpeg" | "gif" | "webp" | "bmp" | "pdf" | "svg" | "mp3" | "wav" | "mp4"
        | "mov" | "webm" | "m4a" | "ogg" | "avif" | "heic" => {
            if file.data.is_empty() {
                return Err("Empty attachment".into());
            }
            dest.assets.push(file.clone());
            Content::Asset
        }
        _ => return Err("Unsupported file type".into()),
    };
    Ok(dest)
}
