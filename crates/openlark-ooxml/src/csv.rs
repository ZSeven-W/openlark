//! RFC 4180 CSV & TSV parser/formatter and column type inference.

use serde::{Deserialize, Serialize};

/// Line ending style for CSV formatting.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum LineEnding {
    #[default]
    Lf,
    Crlf,
}

impl LineEnding {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Lf => "\n",
            Self::Crlf => "\r\n",
        }
    }
}

/// Options for parsing and formatting delimited text.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CsvOptions {
    pub delimiter: char,
    pub line_ending: LineEnding,
}

impl Default for CsvOptions {
    fn default() -> Self {
        Self {
            delimiter: ',',
            line_ending: LineEnding::Lf,
        }
    }
}

/// Inferred column semantic type from cell values.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ColumnType {
    Number,
    Boolean,
    Date,
    Text,
}

/// Parse RFC 4180 CSV text with default comma delimiter.
pub fn parse_csv(text: &str) -> Vec<Vec<String>> {
    parse_csv_with_options(text, CsvOptions::default())
}

/// Parse delimited text according to RFC 4180 rules.
/// Supports UTF-8 BOM, quoted fields, doubled quotes (`""`), embedded delimiters/newlines,
/// and both CRLF and LF line endings.
pub fn parse_csv_with_options(text: &str, options: CsvOptions) -> Vec<Vec<String>> {
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    if text.is_empty() {
        return Vec::new();
    }

    let delim = options.delimiter;
    let mut rows: Vec<Vec<String>> = Vec::new();
    let mut row: Vec<String> = Vec::new();
    let mut field = String::new();
    let mut in_quotes = false;
    let mut chars = text.chars().peekable();

    while let Some(ch) = chars.next() {
        if in_quotes {
            if ch == '"' {
                if chars.peek() == Some(&'"') {
                    field.push('"');
                    chars.next();
                } else {
                    in_quotes = false;
                }
            } else {
                field.push(ch);
            }
            continue;
        }

        if ch == '"' && field.is_empty() {
            in_quotes = true;
        } else if ch == delim {
            row.push(std::mem::take(&mut field));
        } else if ch == '\r' {
            if chars.peek() == Some(&'\n') {
                chars.next();
            }
            row.push(std::mem::take(&mut field));
            rows.push(std::mem::take(&mut row));
        } else if ch == '\n' {
            row.push(std::mem::take(&mut field));
            rows.push(std::mem::take(&mut row));
        } else {
            field.push(ch);
        }
    }

    if !field.is_empty() || !row.is_empty() {
        row.push(field);
        rows.push(row);
    }
    rows
}

/// Format rows into RFC 4180 CSV using `,` and `\n`.
pub fn format_csv<R, S>(rows: &[R]) -> String
where
    R: AsRef<[S]>,
    S: AsRef<str>,
{
    format_csv_with_options(rows, CsvOptions::default())
}

/// Format rows into delimited text with explicit options.
pub fn format_csv_with_options<R, S>(rows: &[R], options: CsvOptions) -> String
where
    R: AsRef<[S]>,
    S: AsRef<str>,
{
    let delim = options.delimiter;
    let eol = options.line_ending.as_str();
    let mut out = String::new();

    for (ri, row) in rows.iter().enumerate() {
        if ri > 0 {
            out.push_str(eol);
        }
        for (ci, cell) in row.as_ref().iter().enumerate() {
            if ci > 0 {
                out.push(delim);
            }
            let s = cell.as_ref();
            if s.contains('"') || s.contains(delim) || s.contains('\n') || s.contains('\r') {
                out.push('"');
                for ch in s.chars() {
                    if ch == '"' {
                        out.push_str("\"\"");
                    } else {
                        out.push(ch);
                    }
                }
                out.push('"');
            } else {
                out.push_str(s);
            }
        }
    }
    out
}

/// Parse Excel-style TSV (`\t` delimiter, quoted fields with `""` escape).
pub fn parse_tsv(text: &str) -> Vec<Vec<String>> {
    parse_csv_with_options(
        text,
        CsvOptions {
            delimiter: '\t',
            line_ending: LineEnding::Lf,
        },
    )
}

/// Format rows as TSV (`\t` delimiter, `\n` line endings).
pub fn format_tsv<R, S>(rows: &[R]) -> String
where
    R: AsRef<[S]>,
    S: AsRef<str>,
{
    format_csv_with_options(
        rows,
        CsvOptions {
            delimiter: '\t',
            line_ending: LineEnding::Lf,
        },
    )
}

fn is_valid_number_str(s: &str) -> bool {
    let trimmed = s.trim();
    if trimmed.is_empty() {
        return false;
    }
    let unsigned = trimmed.strip_prefix(['+', '-']).unwrap_or(trimmed);
    if unsigned.is_empty() {
        return false;
    }
    // Preserve leading-zero identifiers like "007" or "0123" as text.
    if unsigned.len() >= 2
        && unsigned.starts_with('0')
        && unsigned.as_bytes()[1].is_ascii_digit()
    {
        return false;
    }
    let Ok(val) = trimmed.parse::<f64>() else {
        return false;
    };
    val.is_finite()
}

fn is_valid_bool_str(s: &str) -> bool {
    matches!(
        s.trim().to_ascii_lowercase().as_str(),
        "true" | "false"
    )
}

fn is_valid_iso_date(s: &str) -> bool {
    let b = s.trim().as_bytes();
    if b.len() < 10 {
        return false;
    }
    // Accept YYYY-MM-DD or YYYY-MM-DD[T| ]HH:MM...
    if b.len() > 10 && b[10] != b'T' && b[10] != b' ' {
        return false;
    }
    if b[4] != b'-' || b[7] != b'-' {
        return false;
    }
    let Ok(year) = std::str::from_utf8(&b[0..4]).unwrap_or("").parse::<u32>() else {
        return false;
    };
    let Ok(month) = std::str::from_utf8(&b[5..7]).unwrap_or("").parse::<u32>() else {
        return false;
    };
    let Ok(day) = std::str::from_utf8(&b[8..10]).unwrap_or("").parse::<u32>() else {
        return false;
    };
    if year < 1 || !(1..=12).contains(&month) || day == 0 {
        return false;
    }
    let is_leap = (year % 4 == 0 && year % 100 != 0) || (year % 400 == 0);
    let max_day = match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 => {
            if is_leap {
                29
            } else {
                28
            }
        }
        _ => return false,
    };
    if day > max_day {
        return false;
    }
    if b.len() == 10 {
        return true;
    }
    // Validate basic HH:MM time suffix
    let time_part = &b[11..];
    time_part.len() >= 5
        && time_part[0].is_ascii_digit()
        && time_part[1].is_ascii_digit()
        && time_part[2] == b':'
        && time_part[3].is_ascii_digit()
        && time_part[4].is_ascii_digit()
}

/// Infer the semantic type of a single non-empty cell value.
/// Returns `None` for empty/whitespace-only cells.
pub fn infer_value_type(value: &str) -> Option<ColumnType> {
    let trimmed = value.trim();
    if trimmed.is_empty() {
        return None;
    }
    if is_valid_bool_str(trimmed) {
        return Some(ColumnType::Boolean);
    }
    if is_valid_number_str(trimmed) {
        return Some(ColumnType::Number);
    }
    if is_valid_iso_date(trimmed) {
        return Some(ColumnType::Date);
    }
    Some(ColumnType::Text)
}

/// Infer column types across a parsed table.
/// If `has_header` is true, row 0 is skipped during type inference.
pub fn infer_column_types<R, S>(rows: &[R], has_header: bool) -> Vec<ColumnType>
where
    R: AsRef<[S]>,
    S: AsRef<str>,
{
    let max_cols = rows.iter().map(|r| r.as_ref().len()).max().unwrap_or(0);
    if max_cols == 0 {
        return Vec::new();
    }
    let start_row = usize::from(has_header);
    let data_rows = rows.get(start_row..).unwrap_or(&[]);

    (0..max_cols)
        .map(|col_idx| {
            let mut inferred: Option<ColumnType> = None;
            for row in data_rows {
                let Some(cell) = row.as_ref().get(col_idx) else {
                    continue;
                };
                let Some(cell_type) = infer_value_type(cell.as_ref()) else {
                    continue;
                };
                inferred = Some(match inferred {
                    None => cell_type,
                    Some(prev) if prev == cell_type => prev,
                    Some(_) => ColumnType::Text,
                });
                if inferred == Some(ColumnType::Text) {
                    break;
                }
            }
            inferred.unwrap_or(ColumnType::Text)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn csv_roundtrip_quotes_newlines_and_bom() {
        let input = "\u{feff}name,notes,count\r\n\"Alice \"\"A\"\"\",\"line1\nline2\",42\r\nBob,\"a,b\",7\r\n";
        let rows = parse_csv(input);
        assert_eq!(
            rows,
            vec![
                vec!["name", "notes", "count"],
                vec!["Alice \"A\"", "line1\nline2", "42"],
                vec!["Bob", "a,b", "7"],
            ]
        );
        let formatted = format_csv(&rows);
        assert_eq!(parse_csv(&formatted), rows);
    }

    #[test]
    fn tsv_roundtrip() {
        let rows = vec![
            vec!["col1", "col2"],
            vec!["a\tb", "c\"d"],
        ];
        let tsv = format_tsv(&rows);
        assert_eq!(parse_tsv(&tsv), rows);
    }

    #[test]
    fn column_type_inference() {
        let rows = vec![
            vec!["id", "score", "active", "joined", "code", "notes"],
            vec!["1", "95.5", "true", "2026-01-15", "007", "hello"],
            vec!["2", "-12", "FALSE", "2024-02-29", "008", ""],
            vec!["3", "", "true", "2025-12-31T08:30:00Z", "009", "world"],
        ];
        assert_eq!(
            infer_column_types(&rows, true),
            vec![
                ColumnType::Number,
                ColumnType::Number,
                ColumnType::Boolean,
                ColumnType::Date,
                ColumnType::Text,
                ColumnType::Text,
            ]
        );

        let mixed = vec![vec!["10"], vec!["abc"]];
        assert_eq!(infer_column_types(&mixed, false), vec![ColumnType::Text]);
    }
}
