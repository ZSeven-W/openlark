//! Bidirectional `.xlsx` workbook codec (SpreadsheetML).
//!
//! Supports multiple worksheets, string/number/boolean/error/formula/cached-value cells,
//! styles (`fonts`, `fills`, `borders`, `numFmts`, `alignment`), merged ranges, frozen panes,
//! column widths, row heights, hyperlinks, comments, defined names, `sharedStrings` & `inlineStr`.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::fmt::Write as _;

use serde::{Deserialize, Serialize};

use crate::xml::{
    attr, canonicalize_namespaces, child, children, escape_xml, parse_xml_with_options,
    text_content, XmlElement, XmlNode, XmlParseOptions,
};
use crate::zip::{
    create_zip_with_options, list_zip, read_zip_entry, CompressionMode, ZipCreateOptions, ZipEntry,
    ZipEntryInput,
};
use crate::{CodecError, Result};

pub const XLSX_MAX_SHEETS: usize = 100;
pub const XLSX_MAX_CELLS: usize = 50_000;
pub const XLSX_MAX_XML_BYTES: usize = 32 * 1024 * 1024;
pub const XLSX_MAX_FILE_BYTES: usize = 20 * 1024 * 1024;

const MAX_ROWS: u32 = 1_048_576;
const MAX_COLS: u32 = 16_384;
const MAX_CELL_TEXT: usize = 32_767;
const MAX_FORMULA: usize = 8_192;
const MAX_ENTRIES: usize = 4_096;

const SHEET_NS_MAIN: &str = "http://schemas.openxmlformats.org/spreadsheetml/2006/main";
const SHEET_NS_STRICT: &str = "http://purl.oclc.org/ooxml/spreadsheetml/main";
const REL_NS_MAIN: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
const REL_NS_STRICT: &str = "http://purl.oclc.org/ooxml/officeDocument/relationships";
const PKG_REL_NS: &str = "http://schemas.openxmlformats.org/package/2006/relationships";
const CONTENT_TYPES_NS: &str = "http://schemas.openxmlformats.org/package/2006/content-types";
const XML_NS: &str = "http://www.w3.org/XML/1998/namespace";

const ERROR_VALUES: &[&str] = &[
    "#NULL!",
    "#DIV/0!",
    "#VALUE!",
    "#REF!",
    "#NAME?",
    "#NUM!",
    "#N/A",
    "#GETTING_DATA",
    "#SPILL!",
    "#CALC!",
];

/// Excel error value inside a cell.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct XlsxCellError {
    pub error: String,
}

/// Scalar cell value in an `.xlsx` worksheet.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum XlsxScalar {
    String(String),
    Number(f64),
    Boolean(bool),
    Error(XlsxCellError),
}

/// Horizontal alignment in an Excel cell.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum HorizontalAlign {
    Left,
    Center,
    Right,
}

impl HorizontalAlign {
    fn as_str(self) -> &'static str {
        match self {
            Self::Left => "left",
            Self::Center => "center",
            Self::Right => "right",
        }
    }
}

/// Vertical alignment in an Excel cell.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum VerticalAlign {
    Top,
    Center,
    Bottom,
}

impl VerticalAlign {
    fn as_str(self) -> &'static str {
        match self {
            Self::Top => "top",
            Self::Center => "center",
            Self::Bottom => "bottom",
        }
    }
}

/// Thin borders on cell edges (`#RRGGBB` optional color).
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct XlsxBorder {
    #[serde(default, skip_serializing_if = "is_false")]
    pub top: bool,
    #[serde(default, skip_serializing_if = "is_false")]
    pub right: bool,
    #[serde(default, skip_serializing_if = "is_false")]
    pub bottom: bool,
    #[serde(default, skip_serializing_if = "is_false")]
    pub left: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub color: Option<String>,
}

/// Cell formatting style (`#RRGGBB` colors, Excel `num_fmt` codes).
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct XlsxStyle {
    #[serde(default, skip_serializing_if = "is_false")]
    pub bold: bool,
    #[serde(default, skip_serializing_if = "is_false")]
    pub italic: bool,
    #[serde(default, skip_serializing_if = "is_false")]
    pub underline: bool,
    #[serde(default, skip_serializing_if = "is_false")]
    pub strike: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub font_name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub font_size: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub color: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fill: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub horizontal: Option<HorizontalAlign>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub vertical: Option<VerticalAlign>,
    #[serde(default, skip_serializing_if = "is_false")]
    pub wrap: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub border: Option<XlsxBorder>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub num_fmt: Option<String>,
}

fn is_false(b: &bool) -> bool {
    !*b
}

impl XlsxStyle {
    pub fn is_empty(&self) -> bool {
        !self.bold
            && !self.italic
            && !self.underline
            && !self.strike
            && self.font_name.is_none()
            && self.font_size.is_none()
            && self.color.is_none()
            && self.fill.is_none()
            && self.horizontal.is_none()
            && self.vertical.is_none()
            && !self.wrap
            && self.border.is_none()
            && self.num_fmt.is_none()
    }
}

/// Zero-based inclusive merged cell rectangle.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct XlsxMerge {
    pub top: u32,
    pub left: u32,
    pub bottom: u32,
    pub right: u32,
}

/// Frozen pane row/column counts.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct XlsxFrozen {
    pub rows: u32,
    pub cols: u32,
}

/// Worksheet cell at zero-based `(row, col)`. Formula strings start with `=`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct XlsxCell {
    pub row: u32,
    pub col: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub value: Option<XlsxScalar>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub formula: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub style: Option<XlsxStyle>,
}

impl XlsxCell {
    pub fn string(row: u32, col: u32, value: impl Into<String>) -> Self {
        Self {
            row,
            col,
            value: Some(XlsxScalar::String(value.into())),
            formula: None,
            style: None,
        }
    }

    pub fn number(row: u32, col: u32, value: f64) -> Self {
        Self {
            row,
            col,
            value: Some(XlsxScalar::Number(value)),
            formula: None,
            style: None,
        }
    }

    pub fn boolean(row: u32, col: u32, value: bool) -> Self {
        Self {
            row,
            col,
            value: Some(XlsxScalar::Boolean(value)),
            formula: None,
            style: None,
        }
    }

    pub fn error(row: u32, col: u32, err: impl Into<String>) -> Self {
        Self {
            row,
            col,
            value: Some(XlsxScalar::Error(XlsxCellError { error: err.into() })),
            formula: None,
            style: None,
        }
    }

    pub fn formula(row: u32, col: u32, formula: impl Into<String>, cached: Option<XlsxScalar>) -> Self {
        Self {
            row,
            col,
            value: cached,
            formula: Some(formula.into()),
            style: None,
        }
    }
}

/// Hyperlink attached to a cell.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct XlsxHyperlink {
    pub row: u32,
    pub col: u32,
    pub target: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tooltip: Option<String>,
}

/// Cell comment.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct XlsxComment {
    pub row: u32,
    pub col: u32,
    pub text: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub author: Option<String>,
}

/// Named range / defined name.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct XlsxDefinedName {
    pub name: String,
    pub reference: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sheet_name: Option<String>,
}

/// A worksheet inside an `.xlsx` workbook.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct XlsxSheet {
    pub name: String,
    pub cells: Vec<XlsxCell>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub merges: Vec<XlsxMerge>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub frozen: Option<XlsxFrozen>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub col_widths: BTreeMap<u32, f64>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub row_heights: BTreeMap<u32, f64>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub hyperlinks: Vec<XlsxHyperlink>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub comments: Vec<XlsxComment>,
}

/// An `.xlsx` workbook.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct XlsxWorkbook {
    pub sheets: Vec<XlsxSheet>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub defined_names: Vec<XlsxDefinedName>,
}

/// Safety bounds for reading and writing `.xlsx` files.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct XlsxLimits {
    pub max_sheets: usize,
    pub max_cells: usize,
    pub max_xml_bytes: usize,
    pub max_file_bytes: usize,
}

impl Default for XlsxLimits {
    fn default() -> Self {
        Self {
            max_sheets: XLSX_MAX_SHEETS,
            max_cells: XLSX_MAX_CELLS,
            max_xml_bytes: XLSX_MAX_XML_BYTES,
            max_file_bytes: XLSX_MAX_FILE_BYTES,
        }
    }
}

/// Options for writing an `.xlsx` archive.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WriteXlsxOptions {
    pub limits: XlsxLimits,
    /// Deduplicate strings into `xl/sharedStrings.xml` (default `true`).
    /// When `false`, strings are written as `inlineStr`.
    pub shared_strings: bool,
    pub compression: CompressionMode,
}

impl Default for WriteXlsxOptions {
    fn default() -> Self {
        Self {
            limits: XlsxLimits::default(),
            shared_strings: true,
            compression: CompressionMode::Deflate,
        }
    }
}

/// Options for reading an `.xlsx` archive.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct ReadXlsxOptions {
    pub limits: XlsxLimits,
}

/// Result of parsing an `.xlsx` archive.
#[derive(Debug, Clone, PartialEq)]
pub struct XlsxImportResult {
    pub workbook: XlsxWorkbook,
    pub warnings: Vec<String>,
}

/// Convert zero-based column index (`0..16384`) into Excel column letters (`A`, `Z`, `AA`, ...).
pub fn column_name(index: u32) -> String {
    if index >= MAX_COLS {
        return String::new();
    }
    let mut n = index + 1;
    let mut chars = Vec::new();
    while n > 0 {
        n -= 1;
        chars.push((b'A' + (n % 26) as u8) as char);
        n /= 26;
    }
    chars.into_iter().rev().collect()
}

/// Parse an A1 cell reference (`"A1"`, `"AB12"`) into zero-based `(row, col)`.
pub fn parse_cell_ref(s: &str) -> Result<(u32, u32)> {
    let bytes = s.as_bytes();
    let mut split = 0;
    while split < bytes.len() && bytes[split].is_ascii_uppercase() {
        split += 1;
    }
    if split == 0 || split > 3 || split == bytes.len() {
        return Err(CodecError::Xlsx("invalid cell reference".to_string()));
    }
    let col_part = &bytes[..split];
    let row_part = &s[split..];
    if row_part.starts_with('0') || !row_part.bytes().all(|b| b.is_ascii_digit()) {
        return Err(CodecError::Xlsx("invalid cell reference".to_string()));
    }
    let mut col: u32 = 0;
    for &b in col_part {
        col = col * 26 + (b - b'A') as u32 + 1;
    }
    let row: u32 = row_part
        .parse()
        .map_err(|_| CodecError::Xlsx("invalid cell reference".to_string()))?;
    if col == 0 || col > MAX_COLS || row == 0 || row > MAX_ROWS {
        return Err(CodecError::Xlsx("cell reference is out of range".to_string()));
    }
    Ok((row - 1, col - 1))
}

fn xml_text(value: &str) -> String {
    escape_xml(value).replace('\r', "&#13;")
}

fn check_xml_text(value: &str, limit: usize, context: &str) -> Result<()> {
    if value.chars().count() > limit {
        return Err(CodecError::Xlsx(format!("{context} is too long")));
    }
    for ch in value.chars() {
        let c = ch as u32;
        if (c < 32 && c != 9 && c != 10 && c != 13) || c == 0xfffe || c == 0xffff {
            return Err(CodecError::Xlsx(format!(
                "{context} contains invalid XML characters"
            )));
        }
    }
    Ok(())
}

fn normalize_hex6(value: &str, context: &str) -> Result<String> {
    let trimmed = value.trim();
    let hex = trimmed.strip_prefix('#').unwrap_or(trimmed);
    if hex.len() != 6 || !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err(CodecError::Xlsx(format!("{context} must be #RRGGBB")));
    }
    Ok(format!("#{}", hex.to_ascii_uppercase()))
}

fn normalize_style(style: &XlsxStyle) -> Result<Option<XlsxStyle>> {
    let mut out = XlsxStyle {
        bold: style.bold,
        italic: style.italic,
        underline: style.underline,
        strike: style.strike,
        ..XlsxStyle::default()
    };
    if let Some(ref name) = style.font_name {
        if !name.is_empty() {
            check_xml_text(name, 31, "font name")?;
            out.font_name = Some(name.clone());
        }
    }
    if let Some(sz) = style.font_size {
        if !sz.is_finite() || !(1.0..=409.0).contains(&sz) {
            return Err(CodecError::Xlsx("font size must be 1 to 409".to_string()));
        }
        out.font_size = Some(sz);
    }
    if let Some(ref c) = style.color {
        if !c.is_empty() {
            out.color = Some(normalize_hex6(c, "font color")?);
        }
    }
    if let Some(ref f) = style.fill {
        if !f.is_empty() {
            out.fill = Some(normalize_hex6(f, "fill color")?);
        }
    }
    out.horizontal = style.horizontal;
    out.vertical = style.vertical;
    out.wrap = style.wrap;
    if let Some(ref b) = style.border {
        if b.top || b.right || b.bottom || b.left {
            let color = match &b.color {
                Some(c) if !c.is_empty() => Some(normalize_hex6(c, "border color")?),
                _ => None,
            };
            out.border = Some(XlsxBorder {
                top: b.top,
                right: b.right,
                bottom: b.bottom,
                left: b.left,
                color,
            });
        }
    }
    if let Some(ref fmt) = style.num_fmt {
        if !fmt.is_empty() && !fmt.eq_ignore_ascii_case("general") {
            check_xml_text(fmt, 255, "number format")?;
            out.num_fmt = Some(fmt.clone());
        }
    }
    if out.is_empty() {
        Ok(None)
    } else {
        Ok(Some(out))
    }
}

fn builtin_formats() -> &'static [(u32, &'static str)] {
    &[
        (1, "0"),
        (2, "0.00"),
        (3, "#,##0"),
        (4, "#,##0.00"),
        (9, "0%"),
        (10, "0.00%"),
        (11, "0.00E+00"),
        (12, "# ?/?"),
        (13, "# ??/??"),
        (14, "m/d/yyyy"),
        (15, "d-mmm-yy"),
        (16, "d-mmm"),
        (17, "mmm-yy"),
        (18, "h:mm AM/PM"),
        (19, "h:mm:ss AM/PM"),
        (20, "h:mm"),
        (21, "h:mm:ss"),
        (22, "m/d/yyyy h:mm"),
        (37, "#,##0 ;(#,##0)"),
        (38, "#,##0 ;[Red](#,##0)"),
        (39, "#,##0.00;(#,##0.00)"),
        (40, "#,##0.00;[Red](#,##0.00)"),
        (45, "mm:ss"),
        (46, "[h]:mm:ss"),
        (47, "mmss.0"),
        (48, "##0.0E+0"),
        (49, "@"),
    ]
}

fn argb(hex: &str) -> String {
    format!("FF{}", hex.trim_start_matches('#').to_ascii_uppercase())
}

struct StyleTable {
    xfs: HashMap<String, usize>,
    fonts: HashMap<String, usize>,
    fills: HashMap<String, usize>,
    borders: HashMap<String, usize>,
    formats: Vec<(String, u32)>,
    format_map: HashMap<String, u32>,
    font_xml: Vec<String>,
    fill_xml: Vec<String>,
    border_xml: Vec<String>,
    xf_xml: Vec<String>,
}

impl StyleTable {
    fn new() -> Self {
        let mut xfs = HashMap::new();
        xfs.insert(String::new(), 0);
        let mut fonts = HashMap::new();
        fonts.insert(String::new(), 0);
        let mut fills = HashMap::new();
        fills.insert(String::new(), 0);
        fills.insert("gray125".to_string(), 1);
        let mut borders = HashMap::new();
        borders.insert(String::new(), 0);

        Self {
            xfs,
            fonts,
            fills,
            borders,
            formats: Vec::new(),
            format_map: HashMap::new(),
            font_xml: vec![r#"<font><sz val="11"/><name val="Calibri"/></font>"#.to_string()],
            fill_xml: vec![
                r#"<fill><patternFill patternType="none"/></fill>"#.to_string(),
                r#"<fill><patternFill patternType="gray125"/></fill>"#.to_string(),
            ],
            border_xml: vec![
                r#"<border><left/><right/><top/><bottom/><diagonal/></border>"#.to_string(),
            ],
            xf_xml: vec![
                r#"<xf numFmtId="0" fontId="0" fillId="0" borderId="0" xfId="0"/>"#.to_string(),
            ],
        }
    }

    fn used(&self) -> bool {
        self.xf_xml.len() > 1
    }

    fn index(&mut self, style: Option<&XlsxStyle>) -> usize {
        let Some(s) = style else {
            return 0;
        };
        if s.is_empty() {
            return 0;
        }
        let key = serde_json::to_string(s).unwrap_or_default();
        if let Some(&idx) = self.xfs.get(&key) {
            return idx;
        }

        let font_id = if s.bold
            || s.italic
            || s.underline
            || s.strike
            || s.font_name.is_some()
            || s.font_size.is_some()
            || s.color.is_some()
        {
            let fkey = format!(
                "{}|{}|{}|{}|{}|{}|{}",
                s.bold,
                s.italic,
                s.underline,
                s.strike,
                s.font_name.as_deref().unwrap_or(""),
                s.font_size.map(|v| v.to_string()).unwrap_or_default(),
                s.color.as_deref().unwrap_or(""),
            );
            if let Some(&id) = self.fonts.get(&fkey) {
                id
            } else {
                let id = self.font_xml.len();
                self.fonts.insert(fkey, id);
                let sz = s.font_size.unwrap_or(11.0);
                let name = s.font_name.as_deref().unwrap_or("Calibri");
                let mut xml = String::from("<font>");
                if s.bold {
                    xml.push_str("<b/>");
                }
                if s.italic {
                    xml.push_str("<i/>");
                }
                if s.strike {
                    xml.push_str("<strike/>");
                }
                if s.underline {
                    xml.push_str("<u/>");
                }
                let _ = write!(xml, r#"<sz val="{sz}"/>"#);
                if let Some(ref c) = s.color {
                    let _ = write!(xml, r#"<color rgb="{}"/>"#, argb(c));
                }
                let _ = write!(xml, r#"<name val="{}"/></font>"#, escape_xml(name));
                self.font_xml.push(xml);
                id
            }
        } else {
            0
        };

        let fill_id = if let Some(ref fill) = s.fill {
            if let Some(&id) = self.fills.get(fill) {
                id
            } else {
                let id = self.fill_xml.len();
                self.fills.insert(fill.clone(), id);
                self.fill_xml.push(format!(
                    r#"<fill><patternFill patternType="solid"><fgColor rgb="{}"/><bgColor indexed="64"/></patternFill></fill>"#,
                    argb(fill)
                ));
                id
            }
        } else {
            0
        };

        let border_id = if let Some(ref b) = s.border {
            let bkey = serde_json::to_string(b).unwrap_or_default();
            if let Some(&id) = self.borders.get(&bkey) {
                id
            } else {
                let id = self.border_xml.len();
                self.borders.insert(bkey, id);
                let color_xml = match &b.color {
                    Some(c) => format!(r#"<color rgb="{}"/>"#, argb(c)),
                    None => r#"<color auto="1"/>"#.to_string(),
                };
                let side = |name: &str, on: bool| -> String {
                    if on {
                        format!(r#"<{name} style="thin">{color_xml}</{name}>"#)
                    } else {
                        format!("<{name}/>")
                    }
                };
                self.border_xml.push(format!(
                    "<border>{}{}{}{}<diagonal/></border>",
                    side("left", b.left),
                    side("right", b.right),
                    side("top", b.top),
                    side("bottom", b.bottom),
                ));
                id
            }
        } else {
            0
        };

        let num_fmt_id = if let Some(ref fmt) = s.num_fmt {
            if let Some(&(id, _)) = builtin_formats().iter().find(|(_, code)| *code == fmt) {
                id
            } else if let Some(&id) = self.format_map.get(fmt) {
                id
            } else {
                let id = 164 + self.formats.len() as u32;
                self.format_map.insert(fmt.clone(), id);
                self.formats.push((fmt.clone(), id));
                id
            }
        } else {
            0
        };

        let mut align_xml = String::new();
        if s.horizontal.is_some() || s.vertical.is_some() || s.wrap {
            align_xml.push_str("<alignment");
            if let Some(h) = s.horizontal {
                let _ = write!(align_xml, r#" horizontal="{}""#, h.as_str());
            }
            if let Some(v) = s.vertical {
                let _ = write!(align_xml, r#" vertical="{}""#, v.as_str());
            }
            if s.wrap {
                align_xml.push_str(r#" wrapText="1""#);
            }
            align_xml.push_str("/>");
        }

        let id = self.xf_xml.len();
        let mut xf = format!(
            r#"<xf numFmtId="{num_fmt_id}" fontId="{font_id}" fillId="{fill_id}" borderId="{border_id}" xfId="0""#
        );
        if num_fmt_id != 0 {
            xf.push_str(r#" applyNumberFormat="1""#);
        }
        if font_id != 0 {
            xf.push_str(r#" applyFont="1""#);
        }
        if fill_id != 0 {
            xf.push_str(r#" applyFill="1""#);
        }
        if border_id != 0 {
            xf.push_str(r#" applyBorder="1""#);
        }
        if !align_xml.is_empty() {
            let _ = write!(xf, r#" applyAlignment="1">{align_xml}</xf>"#);
        } else {
            xf.push_str("/>");
        }
        self.xf_xml.push(xf);
        self.xfs.insert(key, id);
        id
    }

    fn xml(&self, ns: &str) -> String {
        let num_fmts = if self.formats.is_empty() {
            String::new()
        } else {
            let mut s = format!(r#"<numFmts count="{}">"#, self.formats.len());
            for (code, id) in &self.formats {
                let _ = write!(
                    s,
                    r#"<numFmt numFmtId="{id}" formatCode="{}"/>"#,
                    escape_xml(code)
                );
            }
            s.push_str("</numFmts>");
            s
        };
        format!(
            r#"<styleSheet xmlns="{ns}">{num_fmts}<fonts count="{}">{}</fonts><fills count="{}">{}</fills><borders count="{}">{}</borders><cellStyleXfs count="1"><xf numFmtId="0" fontId="0" fillId="0" borderId="0"/></cellStyleXfs><cellXfs count="{}">{}</cellXfs><cellStyles count="1"><cellStyle name="Normal" xfId="0" builtinId="0"/></cellStyles></styleSheet>"#,
            self.font_xml.len(),
            self.font_xml.join(""),
            self.fill_xml.len(),
            self.fill_xml.join(""),
            self.border_xml.len(),
            self.border_xml.join(""),
            self.xf_xml.len(),
            self.xf_xml.join(""),
        )
    }
}

struct SharedStringTable {
    map: HashMap<String, usize>,
    items: Vec<String>,
    count: usize,
}

impl SharedStringTable {
    fn new() -> Self {
        Self {
            map: HashMap::new(),
            items: Vec::new(),
            count: 0,
        }
    }

    fn intern(&mut self, value: &str) -> usize {
        self.count += 1;
        if let Some(&idx) = self.map.get(value) {
            return idx;
        }
        let idx = self.items.len();
        self.items.push(value.to_string());
        self.map.insert(value.to_string(), idx);
        idx
    }

    fn xml(&self, ns: &str) -> String {
        let mut out = format!(
            r#"<sst xmlns="{ns}" count="{}" uniqueCount="{}">"#,
            self.count,
            self.items.len()
        );
        for item in &self.items {
            let _ = write!(out, r#"<si><t xml:space="preserve">{}</t></si>"#, xml_text(item));
        }
        out.push_str("</sst>");
        out
    }
}

fn validate_sheet_name(name: &str) -> Result<()> {
    if name.is_empty()
        || name.chars().count() > 31
        || name.starts_with('\'')
        || name.ends_with('\'')
        || name.chars().any(|c| {
            matches!(c, '[' | ']' | ':' | '*' | '?' | '/' | '\\') || (c as u32) < 0x20
        })
    {
        return Err(CodecError::Xlsx("invalid sheet name".to_string()));
    }
    check_xml_text(name, 31, "sheet name")
}

fn safe_hyperlink_url(target: &str) -> Result<&str> {
    let lower = target.to_ascii_lowercase();
    if lower.starts_with("http://") || lower.starts_with("https://") || lower.starts_with("mailto:") {
        Ok(target)
    } else {
        Err(CodecError::Xlsx("unsupported hyperlink URL scheme".to_string()))
    }
}

/// Write an [`XlsxWorkbook`] into `.xlsx` bytes with default options (DEFLATE + sharedStrings).
pub fn write_xlsx(workbook: &XlsxWorkbook) -> Result<Vec<u8>> {
    write_xlsx_with_options(workbook, WriteXlsxOptions::default())
}

/// Write an [`XlsxWorkbook`] into `.xlsx` bytes with explicit options.
pub fn write_xlsx_with_options(
    workbook: &XlsxWorkbook,
    options: WriteXlsxOptions,
) -> Result<Vec<u8>> {
    let limits = options.limits;
    if workbook.sheets.is_empty() || workbook.sheets.len() > limits.max_sheets {
        return Err(CodecError::Xlsx(format!(
            "workbook must contain 1 to {} sheets",
            limits.max_sheets
        )));
    }

    let mut sheet_names = HashSet::new();
    let mut sheet_name_to_idx = HashMap::new();
    let mut styles = StyleTable::new();
    let mut sst = options.shared_strings.then(SharedStringTable::new);

    struct BuiltSheet {
        name: String,
        views: String,
        cols: String,
        rows: String,
        merges: String,
        hyperlinks: String,
        comments_xml: String,
        rels: Vec<(String, &'static str, String, bool)>,
    }

    let mut built_sheets = Vec::with_capacity(workbook.sheets.len());
    let mut cells_total: usize = 0;
    let mut xml_bytes: usize = 0;

    for (sheet_idx, sheet) in workbook.sheets.iter().enumerate() {
        validate_sheet_name(&sheet.name)?;
        let folded = sheet.name.to_ascii_lowercase();
        if !sheet_names.insert(folded.clone()) {
            return Err(CodecError::Xlsx("duplicate sheet name".to_string()));
        }
        sheet_name_to_idx.insert(folded, sheet_idx);
        cells_total = cells_total.saturating_add(sheet.cells.len());
        if cells_total > limits.max_cells {
            return Err(CodecError::Xlsx("too many cells".to_string()));
        }

        // Views (frozen panes)
        let views = if let Some(frozen) = sheet.frozen {
            if frozen.rows >= MAX_ROWS || frozen.cols >= MAX_COLS {
                return Err(CodecError::Xlsx("invalid frozen panes".to_string()));
            }
            if frozen.rows > 0 || frozen.cols > 0 {
                let pane = match (frozen.rows > 0, frozen.cols > 0) {
                    (true, true) => "bottomRight",
                    (true, false) => "bottomLeft",
                    (false, true) => "topRight",
                    (false, false) => unreachable!(),
                };
                let x_attr = if frozen.cols > 0 {
                    format!(r#" xSplit="{}""#, frozen.cols)
                } else {
                    String::new()
                };
                let y_attr = if frozen.rows > 0 {
                    format!(r#" ySplit="{}""#, frozen.rows)
                } else {
                    String::new()
                };
                format!(
                    r#"<sheetViews><sheetView workbookViewId="0"><pane{x_attr}{y_attr} topLeftCell="{}{}" activePane="{pane}" state="frozen"/></sheetView></sheetViews>"#,
                    column_name(frozen.cols),
                    frozen.rows + 1,
                )
            } else {
                String::new()
            }
        } else {
            String::new()
        };

        // Col widths
        let cols_xml = if sheet.col_widths.is_empty() {
            String::new()
        } else {
            let mut s = String::from("<cols>");
            for (&col_idx, &w) in &sheet.col_widths {
                if col_idx >= MAX_COLS || !w.is_finite() || w <= 0.0 || w > 255.0 {
                    return Err(CodecError::Xlsx("invalid column width".to_string()));
                }
                let _ = write!(
                    s,
                    r#"<col min="{}" max="{}" width="{:.2}" customWidth="1"/>"#,
                    col_idx + 1,
                    col_idx + 1,
                    w
                );
            }
            s.push_str("</cols>");
            s
        };

        // Row heights validation
        for (&row_idx, &h) in &sheet.row_heights {
            if row_idx >= MAX_ROWS || !h.is_finite() || h <= 0.0 || h > 409.0 {
                return Err(CodecError::Xlsx("invalid row height".to_string()));
            }
        }

        // Merges
        let merges_xml = if sheet.merges.is_empty() {
            String::new()
        } else {
            if sheet.merges.len() > 10_000 {
                return Err(CodecError::Xlsx("too many merge ranges".to_string()));
            }
            let mut covered = HashSet::new();
            let mut s = format!(r#"<mergeCells count="{}">"#, sheet.merges.len());
            for m in &sheet.merges {
                if m.bottom >= MAX_ROWS
                    || m.right >= MAX_COLS
                    || m.top > m.bottom
                    || m.left > m.right
                    || (m.top == m.bottom && m.left == m.right)
                {
                    return Err(CodecError::Xlsx("invalid merge range".to_string()));
                }
                let area = (m.bottom - m.top + 1) as u64 * (m.right - m.left + 1) as u64;
                if area > 1_000_000 {
                    return Err(CodecError::Xlsx("merge range is too large".to_string()));
                }
                for r in m.top..=m.bottom {
                    for c in m.left..=m.right {
                        if !covered.insert((r, c)) {
                            return Err(CodecError::Xlsx("overlapping merge ranges".to_string()));
                        }
                    }
                }
                let _ = write!(
                    s,
                    r#"<mergeCell ref="{}{}:{}{}"/>"#,
                    column_name(m.left),
                    m.top + 1,
                    column_name(m.right),
                    m.bottom + 1
                );
            }
            s.push_str("</mergeCells>");
            s
        };

        // Hyperlinks & Comments rels
        let mut rels: Vec<(String, &'static str, String, bool)> = Vec::new();
        let hyperlinks_xml = if sheet.hyperlinks.is_empty() {
            String::new()
        } else {
            if sheet.hyperlinks.len() > 5_000 {
                return Err(CodecError::Xlsx("too many hyperlinks".to_string()));
            }
            let mut s = String::from("<hyperlinks>");
            for hl in &sheet.hyperlinks {
                if hl.row >= MAX_ROWS || hl.col >= MAX_COLS {
                    return Err(CodecError::Xlsx("invalid hyperlink coordinates".to_string()));
                }
                let url = safe_hyperlink_url(&hl.target)?;
                let rid = format!("rId{}", rels.len() + 1);
                rels.push((rid.clone(), "hyperlink", url.to_string(), true));
                let addr = format!("{}{}", column_name(hl.col), hl.row + 1);
                let tip = match &hl.tooltip {
                    Some(t) => format!(r#" tooltip="{}""#, escape_xml(t)),
                    None => String::new(),
                };
                let _ = write!(s, r#"<hyperlink ref="{addr}" r:id="{rid}"{tip}/>"#);
            }
            s.push_str("</hyperlinks>");
            s
        };

        let comments_xml = if sheet.comments.is_empty() {
            String::new()
        } else {
            if sheet.comments.len() > 5_000 {
                return Err(CodecError::Xlsx("too many comments".to_string()));
            }
            let mut author_map: HashMap<String, usize> = HashMap::new();
            let mut authors: Vec<String> = Vec::new();
            let mut seen_coords = HashSet::new();
            let mut items = String::new();
            for cm in &sheet.comments {
                if cm.row >= MAX_ROWS || cm.col >= MAX_COLS {
                    return Err(CodecError::Xlsx("invalid comment coordinates".to_string()));
                }
                check_xml_text(&cm.text, MAX_CELL_TEXT, "comment text")?;
                let author = cm.author.as_deref().unwrap_or("");
                check_xml_text(author, 255, "comment author")?;
                if !seen_coords.insert((cm.row, cm.col)) {
                    return Err(CodecError::Xlsx("duplicate comment coordinate".to_string()));
                }
                let author_id = if let Some(&id) = author_map.get(author) {
                    id
                } else {
                    let id = authors.len();
                    authors.push(author.to_string());
                    author_map.insert(author.to_string(), id);
                    id
                };
                let addr = format!("{}{}", column_name(cm.col), cm.row + 1);
                let _ = write!(
                    items,
                    r#"<comment ref="{addr}" authorId="{author_id}"><text><t xml:space="preserve">{}</t></text></comment>"#,
                    xml_text(&cm.text)
                );
            }
            let authors_xml: String = authors
                .iter()
                .map(|a| format!("<author>{}</author>", xml_text(a)))
                .collect();
            let rid = format!("rId{}", rels.len() + 1);
            rels.push((
                rid,
                "comments",
                format!("../comments{}.xml", sheet_idx + 1),
                false,
            ));
            format!(
                r#"<comments xmlns="{SHEET_NS_MAIN}"><authors>{authors_xml}</authors><commentList>{items}</commentList></comments>"#
            )
        };

        // Cells grouped by row
        let mut seen_cells = HashSet::new();
        let mut row_cells: BTreeMap<u32, Vec<(u32, String)>> = BTreeMap::new();
        for &r in sheet.row_heights.keys() {
            row_cells.entry(r).or_default();
        }

        for cell in &sheet.cells {
            if cell.row >= MAX_ROWS || cell.col >= MAX_COLS {
                return Err(CodecError::Xlsx("cell coordinates are out of range".to_string()));
            }
            if !seen_cells.insert((cell.row, cell.col)) {
                return Err(CodecError::Xlsx("duplicate cell coordinate".to_string()));
            }
            let norm_style = match &cell.style {
                Some(s) => normalize_style(s)?,
                None => None,
            };
            let style_idx = styles.index(norm_style.as_ref());
            let s_attr = if style_idx > 0 {
                format!(r#" s="{style_idx}""#)
            } else {
                String::new()
            };
            let addr = format!("{}{}", column_name(cell.col), cell.row + 1);

            let c_xml = match (&cell.formula, &cell.value) {
                (None, None) => {
                    if cell.style.is_none() {
                        return Err(CodecError::Xlsx(
                            "empty cell must have value, formula, or style".to_string(),
                        ));
                    }
                    format!(r#"<c r="{addr}"{s_attr}/>"#)
                }
                (None, Some(XlsxScalar::String(text))) => {
                    check_xml_text(text, MAX_CELL_TEXT, "cell text")?;
                    if let Some(ref mut table) = sst {
                        let idx = table.intern(text);
                        format!(r#"<c r="{addr}"{s_attr} t="s"><v>{idx}</v></c>"#)
                    } else {
                        format!(
                            r#"<c r="{addr}"{s_attr} t="inlineStr"><is><t xml:space="preserve">{}</t></is></c>"#,
                            xml_text(text)
                        )
                    }
                }
                (None, Some(XlsxScalar::Number(num))) => {
                    if !num.is_finite() {
                        return Err(CodecError::Xlsx("cell number must be finite".to_string()));
                    }
                    format!(r#"<c r="{addr}"{s_attr}><v>{num}</v></c>"#)
                }
                (None, Some(XlsxScalar::Boolean(b))) => {
                    let v = if *b { "1" } else { "0" };
                    format!(r#"<c r="{addr}"{s_attr} t="b"><v>{v}</v></c>"#)
                }
                (None, Some(XlsxScalar::Error(e))) => {
                    if !ERROR_VALUES.contains(&e.error.as_str()) {
                        return Err(CodecError::Xlsx(format!("unsupported error {}", e.error)));
                    }
                    format!(
                        r#"<c r="{addr}"{s_attr} t="e"><v>{}</v></c>"#,
                        xml_text(&e.error)
                    )
                }
                (Some(formula), cached) => {
                    if !formula.starts_with('=') || formula.len() < 2 {
                        return Err(CodecError::Xlsx(
                            "formula must start with = and contain an expression".to_string(),
                        ));
                    }
                    check_xml_text(formula, MAX_FORMULA, "formula")?;
                    let f_body = xml_text(&formula[1..]);
                    let (t_attr, v_xml) = match cached {
                        None => ("", String::new()),
                        Some(XlsxScalar::String(text)) => {
                            if text.is_empty() {
                                return Err(CodecError::Xlsx(
                                    "empty formula cache is ambiguous; omit value".to_string(),
                                ));
                            }
                            check_xml_text(text, MAX_CELL_TEXT, "cell text")?;
                            (r#" t="str""#, format!("<v>{}</v>", xml_text(text)))
                        }
                        Some(XlsxScalar::Number(num)) => {
                            if !num.is_finite() {
                                return Err(CodecError::Xlsx(
                                    "formula cached number must be finite".to_string(),
                                ));
                            }
                            ("", format!("<v>{num}</v>"))
                        }
                        Some(XlsxScalar::Boolean(b)) => {
                            let v = if *b { "1" } else { "0" };
                            (r#" t="b""#, format!("<v>{v}</v>"))
                        }
                        Some(XlsxScalar::Error(e)) => {
                            if !ERROR_VALUES.contains(&e.error.as_str()) {
                                return Err(CodecError::Xlsx(format!(
                                    "unsupported error {}",
                                    e.error
                                )));
                            }
                            (r#" t="e""#, format!("<v>{}</v>", xml_text(&e.error)))
                        }
                    };
                    format!(r#"<c r="{addr}"{s_attr}{t_attr}><f>{f_body}</f>{v_xml}</c>"#)
                }
            };

            xml_bytes += c_xml.len();
            if xml_bytes > limits.max_xml_bytes {
                return Err(CodecError::Xlsx(
                    "workbook content exceeds the export limit".to_string(),
                ));
            }
            row_cells
                .entry(cell.row)
                .or_default()
                .push((cell.col, c_xml));
        }

        let mut rows_xml = String::new();
        for (row_idx, mut cols_vec) in row_cells {
            cols_vec.sort_by_key(|(c, _)| *c);
            let ht_attr = match sheet.row_heights.get(&row_idx) {
                Some(&h) => format!(r#" ht="{h:.2}" customHeight="1""#),
                None => String::new(),
            };
            if cols_vec.is_empty() {
                let _ = write!(rows_xml, r#"<row r="{}"{ht_attr}/>"#, row_idx + 1);
            } else {
                let _ = write!(rows_xml, r#"<row r="{}"{ht_attr}>"#, row_idx + 1);
                for (_, c_xml) in cols_vec {
                    rows_xml.push_str(&c_xml);
                }
                rows_xml.push_str("</row>");
            }
        }

        built_sheets.push(BuiltSheet {
            name: sheet.name.clone(),
            views,
            cols: cols_xml,
            rows: rows_xml,
            merges: merges_xml,
            hyperlinks: hyperlinks_xml,
            comments_xml,
            rels,
        });
    }

    // Defined names
    let defined_names_xml = if workbook.defined_names.is_empty() {
        String::new()
    } else {
        if workbook.defined_names.len() > 1_000 {
            return Err(CodecError::Xlsx("too many defined names".to_string()));
        }
        let mut s = String::from("<definedNames>");
        for dn in &workbook.defined_names {
            if dn.name.is_empty() || dn.reference.is_empty() {
                return Err(CodecError::Xlsx("invalid defined name".to_string()));
            }
            let local_attr = match &dn.sheet_name {
                Some(sn) => {
                    let idx = sheet_name_to_idx
                        .get(&sn.to_ascii_lowercase())
                        .ok_or_else(|| {
                            CodecError::Xlsx("defined name references unknown sheet".to_string())
                        })?;
                    format!(r#" localSheetId="{idx}""#)
                }
                None => String::new(),
            };
            let ref_clean = dn.reference.strip_prefix('=').unwrap_or(&dn.reference);
            let _ = write!(
                s,
                r#"<definedName name="{}"{local_attr}>{}</definedName>"#,
                escape_xml(&dn.name),
                escape_xml(ref_clean)
            );
        }
        s.push_str("</definedNames>");
        s
    };

    let header = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>"#;
    let mut entries = Vec::new();
    let mut add = |name: &str, body: String| -> Result<()> {
        let mut full = String::with_capacity(header.len() + body.len());
        full.push_str(header);
        full.push_str(&body);
        xml_bytes += full.len();
        if xml_bytes > limits.max_xml_bytes * 2 {
            return Err(CodecError::Xlsx(
                "workbook XML exceeds the export limit".to_string(),
            ));
        }
        entries.push(ZipEntryInput::new(name, full.into_bytes()));
        Ok(())
    };

    let with_styles = styles.used();
    let with_sst = sst.as_ref().is_some_and(|t| !t.items.is_empty());
    let mut next_rel_id = built_sheets.len() + 1;
    let styles_rel_id = if with_styles {
        let id = next_rel_id;
        next_rel_id += 1;
        id
    } else {
        0
    };
    let sst_rel_id = if with_sst { next_rel_id } else { 0 };

    let mut ct = format!(
        r#"<Types xmlns="{CONTENT_TYPES_NS}"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Default Extension="xml" ContentType="application/xml"/><Override PartName="/xl/workbook.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.sheet.main+xml"/>"#
    );
    for (i, sheet) in built_sheets.iter().enumerate() {
        let _ = write!(
            ct,
            r#"<Override PartName="/xl/worksheets/sheet{}.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.worksheet+xml"/>"#,
            i + 1
        );
        if !sheet.comments_xml.is_empty() {
            let _ = write!(
                ct,
                r#"<Override PartName="/xl/comments{}.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.comments+xml"/>"#,
                i + 1
            );
        }
    }
    if with_styles {
        ct.push_str(r#"<Override PartName="/xl/styles.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.styles+xml"/>"#);
    }
    if with_sst {
        ct.push_str(r#"<Override PartName="/xl/sharedStrings.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.sharedStrings+xml"/>"#);
    }
    ct.push_str("</Types>");
    add("[Content_Types].xml", ct)?;

    add(
        "_rels/.rels",
        format!(
            r#"<Relationships xmlns="{PKG_REL_NS}"><Relationship Id="rId1" Type="{REL_NS_MAIN}/officeDocument" Target="xl/workbook.xml"/></Relationships>"#
        ),
    )?;

    let sheets_tag: String = built_sheets
        .iter()
        .enumerate()
        .map(|(i, s)| {
            format!(
                r#"<sheet name="{}" sheetId="{}" r:id="rId{}"/>"#,
                escape_xml(&s.name),
                i + 1,
                i + 1
            )
        })
        .collect();
    add(
        "xl/workbook.xml",
        format!(
            r#"<workbook xmlns="{SHEET_NS_MAIN}" xmlns:r="{REL_NS_MAIN}"><sheets>{sheets_tag}</sheets>{defined_names_xml}<calcPr calcMode="auto" fullCalcOnLoad="1" forceFullCalc="1"/></workbook>"#
        ),
    )?;

    let mut wb_rels = format!(r#"<Relationships xmlns="{PKG_REL_NS}">"#);
    for i in 0..built_sheets.len() {
        let _ = write!(
            wb_rels,
            r#"<Relationship Id="rId{}" Type="{REL_NS_MAIN}/worksheet" Target="worksheets/sheet{}.xml"/>"#,
            i + 1,
            i + 1
        );
    }
    if with_styles {
        let _ = write!(
            wb_rels,
            r#"<Relationship Id="rId{styles_rel_id}" Type="{REL_NS_MAIN}/styles" Target="styles.xml"/>"#
        );
    }
    if with_sst {
        let _ = write!(
            wb_rels,
            r#"<Relationship Id="rId{sst_rel_id}" Type="{REL_NS_MAIN}/sharedStrings" Target="sharedStrings.xml"/>"#
        );
    }
    wb_rels.push_str("</Relationships>");
    add("xl/_rels/workbook.xml.rels", wb_rels)?;

    for (i, sheet) in built_sheets.iter().enumerate() {
        let r_ns_attr = if sheet.hyperlinks.is_empty() {
            String::new()
        } else {
            format!(r#" xmlns:r="{REL_NS_MAIN}""#)
        };
        add(
            &format!("xl/worksheets/sheet{}.xml", i + 1),
            format!(
                r#"<worksheet xmlns="{SHEET_NS_MAIN}"{r_ns_attr}>{}{}<sheetData>{}</sheetData>{}{}</worksheet>"#,
                sheet.views, sheet.cols, sheet.rows, sheet.merges, sheet.hyperlinks
            ),
        )?;
        if !sheet.comments_xml.is_empty() {
            add(&format!("xl/comments{}.xml", i + 1), sheet.comments_xml.clone())?;
        }
        if !sheet.rels.is_empty() {
            let mut srels = format!(r#"<Relationships xmlns="{PKG_REL_NS}">"#);
            for (id, kind, target, external) in &sheet.rels {
                let ext_attr = if *external { r#" TargetMode="External""# } else { "" };
                let _ = write!(
                    srels,
                    r#"<Relationship Id="{id}" Type="{REL_NS_MAIN}/{kind}" Target="{}"{ext_attr}/>"#,
                    escape_xml(target)
                );
            }
            srels.push_str("</Relationships>");
            add(&format!("xl/worksheets/_rels/sheet{}.xml.rels", i + 1), srels)?;
        }
    }

    if with_styles {
        add("xl/styles.xml", styles.xml(SHEET_NS_MAIN))?;
    }
    if with_sst {
        if let Some(table) = sst {
            add("xl/sharedStrings.xml", table.xml(SHEET_NS_MAIN))?;
        }
    }

    let zip = create_zip_with_options(
        &entries,
        ZipCreateOptions {
            compression: options.compression,
            ..Default::default()
        },
    )?;
    if zip.len() > limits.max_file_bytes {
        return Err(CodecError::Xlsx(
            "XLSX file exceeds the export limit".to_string(),
        ));
    }
    Ok(zip)
}

fn xlsx_ns_map() -> &'static [(&'static str, &'static str)] {
    &[
        (SHEET_NS_MAIN, ""),
        (SHEET_NS_STRICT, ""),
        (REL_NS_MAIN, "r"),
        (REL_NS_STRICT, "r"),
        (PKG_REL_NS, "pkg"),
        (CONTENT_TYPES_NS, "ct"),
        (XML_NS, "xml"),
    ]
}

fn safe_package_path(base: &str, target: &str) -> Result<String> {
    if target.is_empty() || target.contains(['\\', '\0', '?', '#']) {
        return Err(CodecError::Xlsx("invalid relationship target".to_string()));
    }
    let mut parts: Vec<&str> = if target.starts_with('/') {
        Vec::new()
    } else {
        let mut base_parts: Vec<&str> = base.split('/').collect();
        base_parts.pop();
        base_parts
    };
    for seg in target.split('/') {
        if seg.is_empty() || seg == "." {
            continue;
        }
        if seg == ".." {
            if parts.pop().is_none() {
                return Err(CodecError::Xlsx(
                    "relationship escapes the package".to_string(),
                ));
            }
        } else {
            parts.push(seg);
        }
    }
    if parts.is_empty() {
        return Err(CodecError::Xlsx("invalid relationship target".to_string()));
    }
    Ok(parts.join("/"))
}

fn rel_path(path: &str) -> String {
    match path.rsplit_once('/') {
        Some((dir, name)) => format!("{dir}/_rels/{name}.rels"),
        None => format!("_rels/{path}.rels"),
    }
}

fn rel_kind(rel_type: &str, kind: &str) -> bool {
    rel_type == format!("{REL_NS_MAIN}/{kind}") || rel_type == format!("{REL_NS_STRICT}/{kind}")
}

#[derive(Clone)]
struct RelEntry {
    id: String,
    rel_type: String,
    target: String,
    external: bool,
}

fn parse_relationships(root: &XmlElement) -> Result<Vec<RelEntry>> {
    if root.name != "pkg:Relationships" && root.name != "Relationships" {
        return Err(CodecError::Xlsx("invalid relationship part".to_string()));
    }
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for el in root.child_elements() {
        if el.name != "pkg:Relationship" && el.name != "Relationship" {
            continue;
        }
        let id = el.attr("Id").unwrap_or("");
        let rel_type = el.attr("Type").unwrap_or("");
        let target = el.attr("Target").unwrap_or("");
        let mode = el.attr("TargetMode").unwrap_or("internal").to_ascii_lowercase();
        if id.is_empty() || rel_type.is_empty() || target.is_empty() || !seen.insert(id.to_string()) {
            return Err(CodecError::Xlsx("invalid or duplicate relationship".to_string()));
        }
        if mode != "internal" && mode != "external" {
            return Err(CodecError::Xlsx(
                "invalid relationship target mode".to_string(),
            ));
        }
        out.push(RelEntry {
            id: id.to_string(),
            rel_type: rel_type.to_string(),
            target: target.to_string(),
            external: mode == "external",
        });
    }
    Ok(out)
}

fn extract_string_item(node: &XmlElement, warnings: &mut BTreeSet<String>) -> Result<String> {
    let direct = children(Some(node), Some("t"));
    let runs = children(Some(node), Some("r"));
    if direct.len() > 1 || (!direct.is_empty() && !runs.is_empty()) {
        return Err(CodecError::Xlsx("invalid rich string".to_string()));
    }
    if !runs.is_empty() {
        warnings.insert("rich_text_formatting_not_preserved".to_string());
    }
    let val = if let Some(t) = direct.first() {
        if t.children.iter().any(|c| matches!(c, XmlNode::Element(_))) {
            return Err(CodecError::Xlsx("unexpected nested text element".to_string()));
        }
        text_content(t)
    } else {
        let mut s = String::new();
        for run in runs {
            let ts = children(Some(run), Some("t"));
            if ts.len() != 1 {
                return Err(CodecError::Xlsx("invalid rich string run".to_string()));
            }
            s.push_str(&text_content(ts[0]));
        }
        s
    };
    check_xml_text(&val, MAX_CELL_TEXT, "cell text")?;
    Ok(val)
}

fn parse_rgb_color(node: Option<&XmlElement>) -> Option<String> {
    let node = node?;
    if let Some(rgb) = node.attr("rgb") {
        if rgb.len() == 8 && rgb.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Some(format!("#{}", rgb[2..].to_ascii_uppercase()));
        }
        if rgb.len() == 6 && rgb.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Some(format!("#{}", rgb.to_ascii_uppercase()));
        }
    }
    None
}

fn attr_on(node: Option<&XmlElement>) -> bool {
    let Some(el) = node else {
        return false;
    };
    !matches!(el.attr("val"), Some("0" | "false"))
}

fn read_styles(root: &XmlElement, warnings: &mut BTreeSet<String>) -> Result<Vec<Option<XlsxStyle>>> {
    if root.name != "styleSheet" {
        return Err(CodecError::Xlsx("invalid styles part".to_string()));
    }
    let mut formats: HashMap<u32, String> = builtin_formats()
        .iter()
        .map(|&(id, code)| (id, code.to_string()))
        .collect();
    if let Some(num_fmts) = child(Some(root), "numFmts") {
        for fmt in children(Some(num_fmts), Some("numFmt")) {
            let id: u32 = fmt
                .attr("numFmtId")
                .and_then(|v| v.parse().ok())
                .ok_or_else(|| CodecError::Xlsx("invalid number format".to_string()))?;
            let code = fmt
                .attr("formatCode")
                .ok_or_else(|| CodecError::Xlsx("invalid number format".to_string()))?;
            formats.insert(id, code.to_string());
        }
    }

    struct FontInfo {
        bold: bool,
        italic: bool,
        strike: bool,
        underline: bool,
        font_size: Option<f64>,
        font_name: Option<String>,
        color: Option<String>,
    }

    let fonts: Vec<FontInfo> = child(Some(root), "fonts")
        .map(|p| children(Some(p), Some("font")))
        .unwrap_or_default()
        .into_iter()
        .map(|font| FontInfo {
            bold: attr_on(child(Some(font), "b")),
            italic: attr_on(child(Some(font), "i")),
            strike: attr_on(child(Some(font), "strike")),
            underline: child(Some(font), "u")
                .is_some_and(|u| u.attr("val") != Some("none")),
            font_size: attr(child(Some(font), "sz"), "val")
                .and_then(|v| v.parse::<f64>().ok())
                .filter(|v| v.is_finite()),
            font_name: attr(child(Some(font), "name"), "val").map(ToString::to_string),
            color: parse_rgb_color(child(Some(font), "color")),
        })
        .collect();

    let fills: Vec<Option<String>> = child(Some(root), "fills")
        .map(|p| children(Some(p), Some("fill")))
        .unwrap_or_default()
        .into_iter()
        .map(|fill| {
            let pattern = child(Some(fill), "patternFill")?;
            let ptype = pattern.attr("patternType").unwrap_or("none");
            if ptype == "none" || ptype == "gray125" {
                return None;
            }
            parse_rgb_color(child(Some(pattern), "fgColor"))
        })
        .collect();

    let borders: Vec<Option<XlsxBorder>> = child(Some(root), "borders")
        .map(|p| children(Some(p), Some("border")))
        .unwrap_or_default()
        .into_iter()
        .map(|border| {
            let mut out = XlsxBorder::default();
            for side in ["left", "right", "top", "bottom"] {
                if let Some(el) = child(Some(border), side) {
                    if let Some(kind) = el.attr("style") {
                        if kind != "none" {
                            match side {
                                "left" => out.left = true,
                                "right" => out.right = true,
                                "top" => out.top = true,
                                "bottom" => out.bottom = true,
                                _ => {}
                            }
                            if out.color.is_none() {
                                out.color = parse_rgb_color(child(Some(el), "color"));
                            }
                        }
                    }
                }
            }
            if out.top || out.right || out.bottom || out.left {
                Some(out)
            } else {
                None
            }
        })
        .collect();

    let base_font = fonts.first();
    let xfs = child(Some(root), "cellXfs")
        .map(|p| children(Some(p), Some("xf")))
        .unwrap_or_default();

    let mut out = Vec::with_capacity(xfs.len());
    for xf in xfs {
        let mut style = XlsxStyle::default();
        let font_idx: usize = xf
            .attr("fontId")
            .and_then(|v| v.parse().ok())
            .unwrap_or(0);
        if let Some(font) = fonts.get(font_idx) {
            style.bold = font.bold;
            style.italic = font.italic;
            style.underline = font.underline;
            style.strike = font.strike;
            style.color = font.color.clone();
            if let Some(ref name) = font.font_name {
                if base_font.and_then(|b| b.font_name.as_ref()) != Some(name) {
                    style.font_name = Some(name.clone());
                }
            }
            if let Some(sz) = font.font_size {
                if base_font.and_then(|b| b.font_size) != Some(sz) {
                    style.font_size = Some(sz);
                }
            }
        }
        let fill_idx: usize = xf
            .attr("fillId")
            .and_then(|v| v.parse().ok())
            .unwrap_or(0);
        if let Some(Some(fill)) = fills.get(fill_idx) {
            style.fill = Some(fill.clone());
        }
        let border_idx: usize = xf
            .attr("borderId")
            .and_then(|v| v.parse().ok())
            .unwrap_or(0);
        if let Some(Some(border)) = borders.get(border_idx) {
            style.border = Some(border.clone());
        }
        let fmt_id: u32 = xf
            .attr("numFmtId")
            .and_then(|v| v.parse().ok())
            .unwrap_or(0);
        if fmt_id != 0 {
            if let Some(code) = formats.get(&fmt_id) {
                style.num_fmt = Some(code.clone());
            } else {
                warnings.insert("cell_formatting_not_preserved".to_string());
            }
        }
        if let Some(align) = child(Some(xf), "alignment") {
            style.horizontal = match align.attr("horizontal") {
                Some("left") => Some(HorizontalAlign::Left),
                Some("center") => Some(HorizontalAlign::Center),
                Some("right") => Some(HorizontalAlign::Right),
                _ => None,
            };
            style.vertical = match align.attr("vertical") {
                Some("top") => Some(VerticalAlign::Top),
                Some("center") => Some(VerticalAlign::Center),
                Some("bottom") => Some(VerticalAlign::Bottom),
                _ => None,
            };
            if let Some(w) = align.attr("wrapText") {
                style.wrap = w != "0" && w != "false";
            }
        }
        out.push(normalize_style(&style).ok().flatten());
    }
    Ok(out)
}

/// Translate cell references inside a shared formula by `(row_delta, col_delta)`.
fn translate_formula(raw: &str, row_delta: i64, col_delta: i64) -> String {
    if !raw.starts_with('=') {
        return raw.to_string();
    }
    let bytes = raw.as_bytes();
    let mut out = String::with_capacity(raw.len());
    out.push('=');
    let mut i = 1;
    while i < bytes.len() {
        if bytes[i] == b'"' {
            out.push('"');
            i += 1;
            while i < bytes.len() {
                let c = bytes[i] as char;
                out.push(c);
                i += 1;
                if c == '"' {
                    if bytes.get(i) == Some(&b'"') {
                        out.push('"');
                        i += 1;
                    } else {
                        break;
                    }
                }
            }
            continue;
        }
        if bytes[i] == b'\'' {
            out.push('\'');
            i += 1;
            while i < bytes.len() {
                let c = bytes[i] as char;
                out.push(c);
                i += 1;
                if c == '\'' {
                    if bytes.get(i) == Some(&b'\'') {
                        out.push('\'');
                        i += 1;
                    } else {
                        break;
                    }
                }
            }
            continue;
        }

        // Check for optional `$` + 1..3 uppercase letters + optional `$` + 1..7 digits
        let prev_is_ident = i > 1
            && (bytes[i - 1].is_ascii_alphanumeric() || bytes[i - 1] == b'_');
        if !prev_is_ident && (bytes[i] == b'$' || bytes[i].is_ascii_uppercase()) {
            if let Some((translated, consumed)) =
                try_translate_a1(&raw[i..], row_delta, col_delta)
            {
                out.push_str(&translated);
                i += consumed;
                continue;
            }
        }
        let ch = raw[i..].chars().next().unwrap();
        out.push(ch);
        i += ch.len_utf8();
    }
    out
}

fn try_translate_a1(s: &str, row_delta: i64, col_delta: i64) -> Option<(String, usize)> {
    let b = s.as_bytes();
    let mut p = 0;
    let col_abs = b.get(p) == Some(&b'$');
    if col_abs {
        p += 1;
    }
    let col_start = p;
    while p < b.len() && b[p].is_ascii_uppercase() {
        p += 1;
    }
    let col_len = p - col_start;
    if col_len == 0 || col_len > 3 {
        return None;
    }
    let row_abs = b.get(p) == Some(&b'$');
    if row_abs {
        p += 1;
    }
    let row_start = p;
    while p < b.len() && b[p].is_ascii_digit() {
        p += 1;
    }
    if p == row_start || p - row_start > 7 {
        return None;
    }
    // Avoid matching function names or identifiers like `A1B` or `LOG10(`
    if matches!(b.get(p), Some(c) if c.is_ascii_alphanumeric() || *c == b'_' || *c == b'(') {
        return None;
    }
    let row_str = &s[row_start..p];
    if row_str.starts_with('0') {
        return None;
    }
    let mut col: u32 = 0;
    for &ch in &b[col_start..col_start + col_len] {
        col = col * 26 + (ch - b'A') as u32 + 1;
    }
    let row: u32 = row_str.parse().ok()?;
    if col == 0 || col > MAX_COLS || row == 0 || row > MAX_ROWS {
        return None;
    }
    let next_row = if row_abs {
        (row - 1) as i64
    } else {
        (row - 1) as i64 + row_delta
    };
    let next_col = if col_abs {
        (col - 1) as i64
    } else {
        (col - 1) as i64 + col_delta
    };
    if next_row < 0
        || next_col < 0
        || next_row >= MAX_ROWS as i64
        || next_col >= MAX_COLS as i64
    {
        return Some(("#REF!".to_string(), p));
    }
    let res = format!(
        "{}{}{}{}",
        if col_abs { "$" } else { "" },
        column_name(next_col as u32),
        if row_abs { "$" } else { "" },
        next_row + 1
    );
    Some((res, p))
}

/// Read an `.xlsx` byte buffer into an [`XlsxImportResult`] with default limits.
pub fn read_xlsx(bytes: &[u8]) -> Result<XlsxImportResult> {
    read_xlsx_with_options(bytes, ReadXlsxOptions::default())
}

/// Read an `.xlsx` byte buffer with explicit limits.
pub fn read_xlsx_with_options(bytes: &[u8], options: ReadXlsxOptions) -> Result<XlsxImportResult> {
    let limits = options.limits;
    if bytes.len() > limits.max_file_bytes {
        return Err(CodecError::Xlsx(
            "XLSX file exceeds the input limit".to_string(),
        ));
    }
    let listed = list_zip(bytes)?;
    if listed.len() > MAX_ENTRIES {
        return Err(CodecError::Xlsx("too many ZIP entries".to_string()));
    }

    let mut entries: HashMap<String, ZipEntry> = HashMap::new();
    let mut folded_names = HashSet::new();
    for entry in listed {
        if entry.name.ends_with('/') {
            continue;
        }
        if entry.name.is_empty()
            || entry.name.starts_with('/')
            || entry.name.contains(['\\', '\0', '\u{fffd}'])
            || entry
                .name
                .split('/')
                .any(|part| part.is_empty() || part == "." || part == "..")
        {
            return Err(CodecError::Xlsx("invalid ZIP entry name".to_string()));
        }
        let folded = entry.name.to_ascii_lowercase();
        if !folded_names.insert(folded) {
            return Err(CodecError::Xlsx("duplicate ZIP entry".to_string()));
        }
        entries.insert(entry.name.clone(), entry);
    }

    let max_part = limits.max_file_bytes;
    let max_total = limits.max_xml_bytes * 2;
    let mut total_xml_bytes: usize = 0;
    let mut xml_cache: HashMap<String, XmlElement> = HashMap::new();

    let mut read_xml = |path: &str| -> Result<XmlElement> {
        if let Some(cached) = xml_cache.get(path) {
            return Ok(cached.clone());
        }
        let entry = entries
            .get(path)
            .ok_or_else(|| CodecError::Xlsx(format!("missing required part: {path}")))?;
        total_xml_bytes = total_xml_bytes.saturating_add(entry.size as usize);
        if total_xml_bytes > max_total {
            return Err(CodecError::Xlsx(
                "XLSX expanded content exceeds the limit".to_string(),
            ));
        }
        let raw = read_zip_entry(bytes, entry, max_part)?;
        let src = std::str::from_utf8(&raw)?;
        let parsed = parse_xml_with_options(
            src,
            XmlParseOptions {
                max_nodes: 250_000,
                max_depth: 512,
            },
        )?;
        let canonical = canonicalize_namespaces(&parsed, xlsx_ns_map())?;
        xml_cache.insert(path.to_string(), canonical.clone());
        Ok(canonical)
    };

    let content_types = read_xml("[Content_Types].xml")?;
    if content_types.name != "ct:Types" {
        return Err(CodecError::Xlsx("invalid content types".to_string()));
    }
    let root_rels = parse_relationships(&read_xml("_rels/.rels")?)?;
    let office_rels: Vec<&RelEntry> = root_rels
        .iter()
        .filter(|r| rel_kind(&r.rel_type, "officeDocument"))
        .collect();
    if office_rels.len() != 1 || office_rels[0].external {
        return Err(CodecError::Xlsx(
            "invalid workbook relationship".to_string(),
        ));
    }
    let workbook_path = safe_package_path("", &office_rels[0].target)?;
    let workbook = read_xml(&workbook_path)?;
    if workbook.name != "workbook" {
        return Err(CodecError::Xlsx("invalid workbook root".to_string()));
    }

    let rels = parse_relationships(&read_xml(&rel_path(&workbook_path))?)?;
    let rel_by_id: HashMap<&str, &RelEntry> =
        rels.iter().map(|r| (r.id.as_str(), r)).collect();
    let mut warnings = BTreeSet::new();

    // Styles
    let style_rels: Vec<&RelEntry> = rels
        .iter()
        .filter(|r| rel_kind(&r.rel_type, "styles"))
        .collect();
    if style_rels.len() > 1 || style_rels.first().is_some_and(|r| r.external) {
        return Err(CodecError::Xlsx("invalid styles relationship".to_string()));
    }
    let cell_styles = if let Some(s_rel) = style_rels.first() {
        let s_root = read_xml(&safe_package_path(&workbook_path, &s_rel.target)?)?;
        read_styles(&s_root, &mut warnings)?
    } else {
        Vec::new()
    };

    // Shared strings
    let sst_rels: Vec<&RelEntry> = rels
        .iter()
        .filter(|r| rel_kind(&r.rel_type, "sharedStrings"))
        .collect();
    if sst_rels.len() > 1 || sst_rels.first().is_some_and(|r| r.external) {
        return Err(CodecError::Xlsx(
            "invalid shared strings relationship".to_string(),
        ));
    }
    let shared_strings: Vec<String> = if let Some(sst_rel) = sst_rels.first() {
        let sst_root = read_xml(&safe_package_path(&workbook_path, &sst_rel.target)?)?;
        if sst_root.name != "sst" {
            return Err(CodecError::Xlsx("invalid shared strings".to_string()));
        }
        let items = children(Some(&sst_root), Some("si"));
        if items.len() > limits.max_cells {
            return Err(CodecError::Xlsx("too many shared strings".to_string()));
        }
        let mut list = Vec::with_capacity(items.len());
        for item in items {
            list.push(extract_string_item(item, &mut warnings)?);
        }
        list
    } else {
        Vec::new()
    };

    let sheets_node = child(Some(&workbook), "sheets")
        .ok_or_else(|| CodecError::Xlsx("invalid workbook sheets".to_string()))?;
    let descriptors = children(Some(sheets_node), Some("sheet"));
    if descriptors.is_empty() || descriptors.len() > limits.max_sheets {
        return Err(CodecError::Xlsx(
            "invalid number of worksheets".to_string(),
        ));
    }

    let mut sheet_names_in_order = Vec::new();
    let mut seen_names = HashSet::new();
    let mut seen_sheet_ids = HashSet::new();
    let mut used_parts = HashSet::new();
    let mut sheets = Vec::with_capacity(descriptors.len());
    let mut total_cells: usize = 0;

    for desc in descriptors {
        let name = desc.attr("name").unwrap_or("");
        validate_sheet_name(name)?;
        if !seen_names.insert(name.to_ascii_lowercase()) {
            return Err(CodecError::Xlsx("duplicate sheet name".to_string()));
        }
        sheet_names_in_order.push(name.to_string());

        let sheet_id: u32 = desc
            .attr("sheetId")
            .and_then(|v| v.parse().ok())
            .filter(|&id| id > 0)
            .ok_or_else(|| CodecError::Xlsx("invalid sheetId".to_string()))?;
        if !seen_sheet_ids.insert(sheet_id) {
            return Err(CodecError::Xlsx("duplicate sheetId".to_string()));
        }

        let rid = desc
            .attr("r:id")
            .ok_or_else(|| CodecError::Xlsx("missing worksheet r:id".to_string()))?;
        let rel = rel_by_id
            .get(rid)
            .copied()
            .ok_or_else(|| CodecError::Xlsx("unknown worksheet r:id".to_string()))?;
        if rel.external || !rel_kind(&rel.rel_type, "worksheet") {
            return Err(CodecError::Xlsx(
                "unsupported worksheet relationship".to_string(),
            ));
        }
        let ws_path = safe_package_path(&workbook_path, &rel.target)?;
        if !used_parts.insert(ws_path.clone()) {
            return Err(CodecError::Xlsx("duplicate worksheet part".to_string()));
        }

        let ws = read_xml(&ws_path)?;
        if ws.name != "worksheet" {
            return Err(CodecError::Xlsx("invalid worksheet part".to_string()));
        }

        // Frozen panes
        let mut frozen = None;
        if let Some(views) = child(Some(&ws), "sheetViews") {
            if let Some(view) = child(Some(views), "sheetView") {
                if let Some(pane) = child(Some(view), "pane") {
                    let state = pane.attr("state").unwrap_or("split");
                    let rows: u32 = pane.attr("ySplit").unwrap_or("0").parse().unwrap_or(0);
                    let cols: u32 = pane.attr("xSplit").unwrap_or("0").parse().unwrap_or(0);
                    if (state == "frozen" || state == "frozenSplit")
                        && rows < MAX_ROWS
                        && cols < MAX_COLS
                        && (rows > 0 || cols > 0)
                    {
                        frozen = Some(XlsxFrozen { rows, cols });
                    }
                }
            }
        }

        // Column widths
        let mut col_widths = BTreeMap::new();
        if let Some(cols_node) = child(Some(&ws), "cols") {
            for col_el in children(Some(cols_node), Some("col")) {
                let min: u32 = col_el.attr("min").and_then(|v| v.parse().ok()).unwrap_or(0);
                let max: u32 = col_el.attr("max").and_then(|v| v.parse().ok()).unwrap_or(0);
                let width: f64 = col_el
                    .attr("width")
                    .and_then(|v| v.parse().ok())
                    .unwrap_or(f64::NAN);
                if min >= 1
                    && max >= min
                    && max - min < 512
                    && max <= MAX_COLS
                    && width.is_finite()
                    && width > 0.0
                    && width <= 255.0
                {
                    let rounded = (width * 100.0).round() / 100.0;
                    for c in (min - 1)..max {
                        col_widths.insert(c, rounded);
                    }
                }
            }
        }

        // Merges
        let mut merges = Vec::new();
        if let Some(merge_cells) = child(Some(&ws), "mergeCells") {
            let items = children(Some(merge_cells), Some("mergeCell"));
            if items.len() > 10_000 {
                return Err(CodecError::Xlsx("too many merged ranges".to_string()));
            }
            for item in items {
                let ref_str = item.attr("ref").unwrap_or("");
                let (a_str, b_str) = ref_str
                    .split_once(':')
                    .ok_or_else(|| CodecError::Xlsx("invalid merge range".to_string()))?;
                let a = parse_cell_ref(a_str)?;
                let b = parse_cell_ref(b_str)?;
                let m = XlsxMerge {
                    top: a.0.min(b.0),
                    left: a.1.min(b.1),
                    bottom: a.0.max(b.0),
                    right: a.1.max(b.1),
                };
                if m.top == m.bottom && m.left == m.right {
                    return Err(CodecError::Xlsx("invalid merge range".to_string()));
                }
                merges.push(m);
            }
        }

        // Worksheet relationships (hyperlinks + comments)
        let ws_rel_path = rel_path(&ws_path);
        let ws_rels = if entries.contains_key(&ws_rel_path) {
            parse_relationships(&read_xml(&ws_rel_path)?)?
        } else {
            Vec::new()
        };
        let ws_rel_map: HashMap<&str, &RelEntry> =
            ws_rels.iter().map(|r| (r.id.as_str(), r)).collect();

        // Hyperlinks
        let mut hyperlinks = Vec::new();
        if let Some(hl_list) = child(Some(&ws), "hyperlinks") {
            for hl in children(Some(hl_list), Some("hyperlink")) {
                let Some(ref_attr) = hl.attr("ref") else {
                    continue;
                };
                let Some(rid) = hl.attr("r:id") else {
                    continue;
                };
                let Some(target_rel) = ws_rel_map.get(rid) else {
                    continue;
                };
                if safe_hyperlink_url(&target_rel.target).is_err() {
                    warnings.insert("worksheet_features_not_preserved".to_string());
                    continue;
                }
                let first_ref = ref_attr.split(':').next().unwrap_or(ref_attr);
                if let Ok((row, col)) = parse_cell_ref(first_ref) {
                    hyperlinks.push(XlsxHyperlink {
                        row,
                        col,
                        target: target_rel.target.clone(),
                        tooltip: hl.attr("tooltip").map(ToString::to_string),
                    });
                }
            }
        }

        // Comments
        let mut comments = Vec::new();
        for c_rel in ws_rels.iter().filter(|r| rel_kind(&r.rel_type, "comments")) {
            if c_rel.external {
                return Err(CodecError::Xlsx("invalid comments relationship".to_string()));
            }
            let c_root = read_xml(&safe_package_path(&ws_path, &c_rel.target)?)?;
            if c_root.name != "comments" {
                return Err(CodecError::Xlsx("invalid comments part".to_string()));
            }
            let authors: Vec<String> = child(Some(&c_root), "authors")
                .map(|a| {
                    children(Some(a), Some("author"))
                        .into_iter()
                        .map(text_content)
                        .collect()
                })
                .unwrap_or_default();
            if let Some(list_node) = child(Some(&c_root), "commentList") {
                let items = children(Some(list_node), Some("comment"));
                if items.len() > 5_000 {
                    return Err(CodecError::Xlsx("too many comments".to_string()));
                }
                for cm in items {
                    let (row, col) = parse_cell_ref(cm.attr("ref").unwrap_or(""))?;
                    let text_node = child(Some(cm), "text")
                        .ok_or_else(|| CodecError::Xlsx("invalid comment".to_string()))?;
                    let body = extract_string_item(text_node, &mut warnings)?;
                    let author = cm
                        .attr("authorId")
                        .and_then(|id| id.parse::<usize>().ok())
                        .and_then(|idx| authors.get(idx))
                        .filter(|a| !a.is_empty())
                        .cloned();
                    comments.push(XlsxComment {
                        row,
                        col,
                        text: body,
                        author,
                    });
                }
            }
        }

        // SheetData
        let sheet_data = child(Some(&ws), "sheetData")
            .ok_or_else(|| CodecError::Xlsx("missing sheetData".to_string()))?;
        let mut cells = Vec::new();
        let mut seen_cells = HashSet::new();
        let mut row_heights = BTreeMap::new();
        let mut shared_formulas: HashMap<String, (String, u32, u32)> = HashMap::new();

        for row_el in children(Some(sheet_data), Some("row")) {
            let row_number: Option<u32> = match row_el.attr("r") {
                Some(r) => {
                    let n: u32 = r
                        .parse()
                        .map_err(|_| CodecError::Xlsx("invalid row reference".to_string()))?;
                    if n == 0 || n > MAX_ROWS {
                        return Err(CodecError::Xlsx("invalid row reference".to_string()));
                    }
                    Some(n)
                }
                None => None,
            };
            if let (Some(rn), Some(ht)) = (row_number, row_el.attr("ht")) {
                if let Ok(h) = ht.parse::<f64>() {
                    if h.is_finite() && h > 0.0 && h <= 409.0 {
                        row_heights.insert(rn - 1, (h * 100.0).round() / 100.0);
                    }
                }
            }

            for cell_el in children(Some(row_el), Some("c")) {
                total_cells += 1;
                if total_cells > limits.max_cells {
                    return Err(CodecError::Xlsx("too many worksheet cells".to_string()));
                }
                let (row, col) = parse_cell_ref(cell_el.attr("r").unwrap_or(""))?;
                if let Some(rn) = row_number {
                    if rn != row + 1 {
                        return Err(CodecError::Xlsx(
                            "cell and row references disagree".to_string(),
                        ));
                    }
                }
                if !seen_cells.insert((row, col)) {
                    return Err(CodecError::Xlsx("duplicate cell reference".to_string()));
                }

                let style = match cell_el.attr("s") {
                    Some(s_str) if s_str != "0" => {
                        let idx: usize = s_str
                            .parse()
                            .map_err(|_| CodecError::Xlsx("invalid style index".to_string()))?;
                        if idx < cell_styles.len() {
                            cell_styles[idx].clone()
                        } else if !cell_styles.is_empty() {
                            return Err(CodecError::Xlsx("invalid style index".to_string()));
                        } else {
                            warnings.insert("cell_formatting_not_preserved".to_string());
                            None
                        }
                    }
                    _ => None,
                };

                let f_nodes = children(Some(cell_el), Some("f"));
                let v_nodes = children(Some(cell_el), Some("v"));
                let is_nodes = children(Some(cell_el), Some("is"));
                if f_nodes.len() > 1 || v_nodes.len() > 1 || is_nodes.len() > 1 {
                    return Err(CodecError::Xlsx("invalid cell content".to_string()));
                }

                let formula = if let Some(f_el) = f_nodes.first() {
                    let kind = f_el.attr("t");
                    if kind == Some("shared") {
                        let si = f_el.attr("si").unwrap_or("");
                        let ref_attr = f_el.attr("ref");
                        let body = text_content(f_el);
                        if !si.is_empty() && ref_attr.is_some() && !body.is_empty() {
                            check_xml_text(&body, MAX_FORMULA - 1, "formula")?;
                            let full = format!("={body}");
                            shared_formulas.insert(si.to_string(), (full.clone(), row, col));
                            Some(full)
                        } else if !si.is_empty() && body.is_empty() {
                            if let Some((master_f, base_r, base_c)) = shared_formulas.get(si) {
                                Some(translate_formula(
                                    master_f,
                                    row as i64 - *base_r as i64,
                                    col as i64 - *base_c as i64,
                                ))
                            } else {
                                return Err(CodecError::Xlsx(
                                    "missing master for shared formula".to_string(),
                                ));
                            }
                        } else {
                            return Err(CodecError::Xlsx(
                                "unsupported shared formula".to_string(),
                            ));
                        }
                    } else if kind.is_some() && kind != Some("normal") {
                        return Err(CodecError::Xlsx(
                            "array or data-table formulas are not supported".to_string(),
                        ));
                    } else {
                        let body = text_content(f_el);
                        check_xml_text(&body, MAX_FORMULA - 1, "formula")?;
                        if body.is_empty() || body.starts_with('=') {
                            return Err(CodecError::Xlsx("invalid formula".to_string()));
                        }
                        Some(format!("={body}"))
                    }
                } else {
                    None
                };

                let cell_type = cell_el.attr("t").unwrap_or("n");
                let raw_val = v_nodes.first().map(|v| text_content(v));
                let mut value = match cell_type {
                    "inlineStr" => {
                        if formula.is_some() || raw_val.is_some() || is_nodes.len() != 1 {
                            return Err(CodecError::Xlsx("invalid inline string".to_string()));
                        }
                        Some(XlsxScalar::String(extract_string_item(
                            is_nodes[0],
                            &mut warnings,
                        )?))
                    }
                    "s" => {
                        if formula.is_some() || !is_nodes.is_empty() {
                            return Err(CodecError::Xlsx("invalid shared string cell".to_string()));
                        }
                        let idx: usize = raw_val
                            .as_deref()
                            .and_then(|s| s.parse().ok())
                            .ok_or_else(|| {
                                CodecError::Xlsx("invalid shared string index".to_string())
                            })?;
                        let s = shared_strings.get(idx).ok_or_else(|| {
                            CodecError::Xlsx("shared string index out of range".to_string())
                        })?;
                        Some(XlsxScalar::String(s.clone()))
                    }
                    "str" => {
                        if !is_nodes.is_empty() {
                            return Err(CodecError::Xlsx("invalid string cell".to_string()));
                        }
                        match raw_val {
                            Some(s) => {
                                check_xml_text(&s, MAX_CELL_TEXT, "cell text")?;
                                Some(XlsxScalar::String(s))
                            }
                            None => None,
                        }
                    }
                    "d" => {
                        let s = raw_val
                            .ok_or_else(|| CodecError::Xlsx("invalid ISO date cell".to_string()))?;
                        check_xml_text(&s, 64, "date cell")?;
                        Some(XlsxScalar::String(s))
                    }
                    "b" => match raw_val.as_deref() {
                        Some("1") => Some(XlsxScalar::Boolean(true)),
                        Some("0") => Some(XlsxScalar::Boolean(false)),
                        Some(_) => {
                            return Err(CodecError::Xlsx("invalid boolean cell".to_string()));
                        }
                        None => None,
                    },
                    "e" => match raw_val {
                        Some(e) => {
                            if !ERROR_VALUES.contains(&e.as_str()) {
                                return Err(CodecError::Xlsx("unsupported error cell".to_string()));
                            }
                            Some(XlsxScalar::Error(XlsxCellError { error: e }))
                        }
                        None => None,
                    },
                    "n" => match raw_val.as_deref() {
                        Some(s) if !s.is_empty() => {
                            let n: f64 = s.parse().map_err(|_| {
                                CodecError::Xlsx("invalid numeric cell".to_string())
                            })?;
                            if !n.is_finite() {
                                return Err(CodecError::Xlsx(
                                    "numeric cell out of range".to_string(),
                                ));
                            }
                            Some(XlsxScalar::Number(n))
                        }
                        _ => None,
                    },
                    other => {
                        return Err(CodecError::Xlsx(format!(
                            "unsupported cell type: {other}"
                        )));
                    }
                };

                if formula.is_some()
                    && cell_type == "str"
                    && matches!(&value, Some(XlsxScalar::String(s)) if s.is_empty())
                {
                    warnings.insert("empty_formula_cache_not_preserved".to_string());
                    value = None;
                }
                if formula.is_none() && cell_type != "n" && value.is_none() {
                    return Err(CodecError::Xlsx("missing typed cell value".to_string()));
                }

                if formula.is_some() || value.is_some() || style.is_some() {
                    cells.push(XlsxCell {
                        row,
                        col,
                        value,
                        formula,
                        style,
                    });
                }
            }
        }

        sheets.push(XlsxSheet {
            name: name.to_string(),
            cells,
            merges,
            frozen,
            col_widths,
            row_heights,
            hyperlinks,
            comments,
        });
    }

    let mut defined_names = Vec::new();
    if let Some(dn_list) = child(Some(&workbook), "definedNames") {
        for dn in children(Some(dn_list), Some("definedName")) {
            let dn_name = dn.attr("name").unwrap_or("");
            let ref_text = text_content(dn).trim().to_string();
            if dn_name.is_empty() || ref_text.is_empty() || dn_name.starts_with("_xlnm.") {
                continue;
            }
            let sheet_name = dn
                .attr("localSheetId")
                .and_then(|s| s.parse::<usize>().ok())
                .and_then(|idx| sheet_names_in_order.get(idx))
                .cloned();
            defined_names.push(XlsxDefinedName {
                name: dn_name.to_string(),
                reference: ref_text,
                sheet_name,
            });
        }
    }

    Ok(XlsxImportResult {
        workbook: XlsxWorkbook {
            sheets,
            defined_names,
        },
        warnings: warnings.into_iter().collect(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn column_name_and_cell_ref_roundtrip() {
        assert_eq!(column_name(0), "A");
        assert_eq!(column_name(25), "Z");
        assert_eq!(column_name(26), "AA");
        assert_eq!(column_name(701), "ZZ");
        assert_eq!(column_name(702), "AAA");
        assert_eq!(parse_cell_ref("AA10").unwrap(), (9, 26));
        assert!(parse_cell_ref("A0").is_err());
        assert!(parse_cell_ref("123").is_err());
    }

    #[test]
    fn xlsx_roundtrip_multiple_sheets_styles_formulas_merges() {
        let s_bold = XlsxStyle {
            bold: true,
            fill: Some("#E1EAFF".to_string()),
            color: Some("#1F2329".to_string()),
            horizontal: Some(HorizontalAlign::Center),
            num_fmt: Some("0.00%".to_string()),
            border: Some(XlsxBorder {
                top: true,
                bottom: true,
                left: true,
                right: true,
                color: Some("#3370FF".to_string()),
            }),
            ..XlsxStyle::default()
        };

        let wb = XlsxWorkbook {
            sheets: vec![
                XlsxSheet {
                    name: "Summary".to_string(),
                    cells: vec![
                        XlsxCell {
                            row: 0,
                            col: 0,
                            value: Some(XlsxScalar::String("Metric".to_string())),
                            formula: None,
                            style: Some(s_bold.clone()),
                        },
                        XlsxCell::string(0, 1, "Value"),
                        XlsxCell::number(1, 0, 42.5),
                        XlsxCell::boolean(1, 1, true),
                        XlsxCell::error(2, 0, "#DIV/0!"),
                        XlsxCell::formula(2, 1, "=A2*2", Some(XlsxScalar::Number(85.0))),
                    ],
                    merges: vec![XlsxMerge {
                        top: 3,
                        left: 0,
                        bottom: 4,
                        right: 1,
                    }],
                    frozen: Some(XlsxFrozen { rows: 1, cols: 0 }),
                    col_widths: BTreeMap::from([(0, 20.0)]),
                    row_heights: BTreeMap::from([(0, 24.0)]),
                    hyperlinks: vec![XlsxHyperlink {
                        row: 0,
                        col: 1,
                        target: "https://example.com".to_string(),
                        tooltip: Some("Open".to_string()),
                    }],
                    comments: vec![XlsxComment {
                        row: 1,
                        col: 0,
                        text: "Checked".to_string(),
                        author: Some("Alice".to_string()),
                    }],
                },
                XlsxSheet {
                    name: "Data".to_string(),
                    cells: vec![XlsxCell::string(0, 0, "Metric")], // tests sharedStrings dedup
                    ..Default::default()
                },
            ],
            defined_names: vec![XlsxDefinedName {
                name: "Target".to_string(),
                reference: "Summary!$B$3".to_string(),
                sheet_name: Some("Summary".to_string()),
            }],
        };

        // SharedStrings + DEFLATE
        let bytes = write_xlsx(&wb).unwrap();
        let entries = list_zip(&bytes).unwrap();
        assert!(entries.iter().any(|e| e.name == "xl/sharedStrings.xml"));

        let decoded = read_xlsx(&bytes).unwrap();
        assert_eq!(decoded.workbook, wb);

        // inlineStr + STORE
        let inline_bytes = write_xlsx_with_options(
            &wb,
            WriteXlsxOptions {
                shared_strings: false,
                compression: CompressionMode::Store,
                ..Default::default()
            },
        )
        .unwrap();
        let inline_entries = list_zip(&inline_bytes).unwrap();
        assert!(!inline_entries.iter().any(|e| e.name == "xl/sharedStrings.xml"));
        let decoded_inline = read_xlsx(&inline_bytes).unwrap();
        assert_eq!(decoded_inline.workbook, wb);
    }

    #[test]
    fn shared_formula_translation_and_bounds() {
        assert_eq!(
            translate_formula("=SUM(A1:$B$2)+C1", 2, 1),
            "=SUM(B3:$B$2)+D3"
        );
        assert_eq!(translate_formula("=A1", -1, 0), "=#REF!");

        // Overlapping merge rejected
        let bad_wb = XlsxWorkbook {
            sheets: vec![XlsxSheet {
                name: "S1".to_string(),
                cells: Vec::new(),
                merges: vec![
                    XlsxMerge {
                        top: 0,
                        left: 0,
                        bottom: 1,
                        right: 1,
                    },
                    XlsxMerge {
                        top: 1,
                        left: 1,
                        bottom: 2,
                        right: 2,
                    },
                ],
                ..Default::default()
            }],
            ..Default::default()
        };
        assert!(write_xlsx(&bad_wb).is_err());
    }
}
