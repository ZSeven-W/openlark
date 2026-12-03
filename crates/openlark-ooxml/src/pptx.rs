//! Bidirectional PresentationML (`.pptx`) deck codec and 16:9 SVG slide renderer.
//!
//! Exports and imports 16:9 widescreen `.pptx` archives preserving slide order,
//! solid backgrounds, `show="0"` hidden slides, layouts (`title`, `blank`, `blank-title`,
//! default), title/body placeholders, text boxes, geometric & connector shapes,
//! tables, embedded images, and speaker notes, plus a deterministic pure-Rust SVG renderer.

use std::collections::{BTreeMap, HashMap};
use std::fmt::Write as _;

use serde::{Deserialize, Serialize};

use crate::xml::{
    child, children, escape_xml, parse_xml_with_options, text_content, XmlElement, XmlNode,
    XmlParseOptions,
};
use crate::zip::{
    create_zip_with_options, list_zip, read_zip_entry, CompressionMode, ZipCreateOptions, ZipEntry,
    ZipEntryInput,
};
use crate::{CodecError, Result};

const SLIDE_CX: i64 = 12_192_000;
const SLIDE_CY: i64 = 6_858_000;
const NOTES_CX: i64 = 6_858_000;
const NOTES_CY: i64 = 9_144_000;

const MAX_IMPORT_PAGES: usize = 100;
const MAX_IMPORT_SHAPES_PER_SLIDE: usize = 100;
const MAX_XML_ENTRY_BYTES: usize = 2 * 1024 * 1024;
const MAX_XML_NODES: usize = 50_000;

const NS_A: &str = "http://schemas.openxmlformats.org/drawingml/2006/main";
const NS_R: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
const NS_P: &str = "http://schemas.openxmlformats.org/presentationml/2006/main";
const NS_RELS: &str = "http://schemas.openxmlformats.org/package/2006/relationships";
const NS_CT: &str = "http://schemas.openxmlformats.org/package/2006/content-types";

const REL_OFFICE_DOC: &str =
    "http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument";
const REL_SLIDE_MASTER: &str =
    "http://schemas.openxmlformats.org/officeDocument/2006/relationships/slideMaster";
const REL_SLIDE_LAYOUT: &str =
    "http://schemas.openxmlformats.org/officeDocument/2006/relationships/slideLayout";
const REL_THEME: &str =
    "http://schemas.openxmlformats.org/officeDocument/2006/relationships/theme";
const REL_SLIDE: &str =
    "http://schemas.openxmlformats.org/officeDocument/2006/relationships/slide";
const REL_NOTES_SLIDE: &str =
    "http://schemas.openxmlformats.org/officeDocument/2006/relationships/notesSlide";
const REL_IMAGE: &str =
    "http://schemas.openxmlformats.org/officeDocument/2006/relationships/image";
const REL_CORE_PROPS: &str =
    "http://schemas.openxmlformats.org/package/2006/relationships/metadata/core-properties";

/// Shape kind on a slide.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum SlideShapeKind {
    #[default]
    Rectangle,
    Ellipse,
    Triangle,
    RoundedRectangle,
    RightTriangle,
    Diamond,
    Pentagon,
    Hexagon,
    Star,
    Parallelogram,
    Trapezoid,
    ArrowRight,
    Line,
    LineArrow,
    LineArrowFilled,
    LineDot,
    LineDoubleArrow,
    Text,
    Image,
    Table,
    Chart,
    Video,
    Audio,
}

impl SlideShapeKind {
    fn is_line(self) -> bool {
        matches!(
            self,
            Self::Line
                | Self::LineArrow
                | Self::LineArrowFilled
                | Self::LineDot
                | Self::LineDoubleArrow
        )
    }

    fn to_prst(self) -> Option<&'static str> {
        match self {
            Self::Rectangle => Some("rect"),
            Self::RoundedRectangle => Some("roundRect"),
            Self::Ellipse => Some("ellipse"),
            Self::Triangle => Some("triangle"),
            Self::RightTriangle => Some("rtTriangle"),
            Self::Diamond => Some("diamond"),
            Self::Pentagon => Some("pentagon"),
            Self::Hexagon => Some("hexagon"),
            Self::Star => Some("star5"),
            Self::Parallelogram => Some("parallelogram"),
            Self::Trapezoid => Some("trapezoid"),
            Self::ArrowRight => Some("rightArrow"),
            _ => None,
        }
    }

    fn from_prst(prst: Option<&str>) -> Self {
        match prst {
            Some("roundRect" | "snip1Rect" | "snip2SameRect" | "round1Rect" | "round2SameRect") => {
                Self::RoundedRectangle
            }
            Some("ellipse" | "oval") => Self::Ellipse,
            Some("triangle") => Self::Triangle,
            Some("rtTriangle") => Self::RightTriangle,
            Some("diamond") => Self::Diamond,
            Some("pentagon" | "homePlate") => Self::Pentagon,
            Some("hexagon") => Self::Hexagon,
            Some("star4" | "star5" | "star6" | "star7" | "star8") => Self::Star,
            Some("parallelogram") => Self::Parallelogram,
            Some("trapezoid") => Self::Trapezoid,
            Some("rightArrow" | "chevron" | "notchedRightArrow") => Self::ArrowRight,
            _ => Self::Rectangle,
        }
    }
}

/// Slide layout hint.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum SlideLayout {
    #[default]
    #[serde(rename = "")]
    Default,
    Title,
    Blank,
    BlankTitle,
}

/// Text alignment inside a slide shape or paragraph.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SlideTextAlign {
    #[default]
    Left,
    Center,
    Right,
}

impl SlideTextAlign {
    fn to_ooxml(self) -> &'static str {
        match self {
            Self::Left => "l",
            Self::Center => "ctr",
            Self::Right => "r",
        }
    }

    fn from_ooxml(val: Option<&str>) -> Self {
        match val {
            Some("ctr") => Self::Center,
            Some("r") => Self::Right,
            _ => Self::Left,
        }
    }
}

/// Normalized `[0..1]` crop rectangle for slide images.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct SlideImageCrop {
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
}

/// Styled run inside a rich text shape paragraph.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SlideTextRun {
    pub text: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bold: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub italic: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub underline: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub color: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub font_size: Option<f64>,
}

/// Rich paragraph inside a text box.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SlideTextParagraph {
    pub runs: Vec<SlideTextRun>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub align: Option<SlideTextAlign>,
    #[serde(default, skip_serializing_if = "is_false")]
    pub bullet: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub level: Option<u8>,
}

/// Table data embedded in a slide shape.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SlideTableData {
    pub rows: Vec<Vec<String>>,
    #[serde(default, skip_serializing_if = "is_false")]
    pub header_row: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub header_fill: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub border_color: Option<String>,
}

/// Chart type for slide chart shapes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SlideChartType {
    #[default]
    Column,
    Bar,
    Line,
    Pie,
}

/// One data series inside a slide chart.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SlideChartSeries {
    pub name: String,
    pub values: Vec<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub color: Option<String>,
}

/// Chart payload inside a slide shape.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SlideChartData {
    #[serde(rename = "type")]
    pub chart_type: SlideChartType,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    pub categories: Vec<String>,
    pub series: Vec<SlideChartSeries>,
}

/// Embedded image asset referenced by `SlideShape::media_id`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SlideMediaAsset {
    pub id: String,
    pub mime_type: String,
    pub data: Vec<u8>,
    pub name: Option<String>,
}

/// Slide theme palette and font family.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SlideTheme {
    pub name: String,
    pub background: String,
    pub primary: String,
    pub secondary: String,
    pub accent: String,
    pub text_dark: String,
    pub text_light: String,
    pub font_family: String,
}

impl Default for SlideTheme {
    fn default() -> Self {
        Self {
            name: "OpenLark Default".to_string(),
            background: "#ffffff".to_string(),
            primary: "#3370ff".to_string(),
            secondary: "#00b42a".to_string(),
            accent: "#ff7d00".to_string(),
            text_dark: "#1f2329".to_string(),
            text_light: "#ffffff".to_string(),
            font_family: "Inter, PingFang SC, Microsoft YaHei, sans-serif".to_string(),
        }
    }
}

/// Shape or text box positioned on a slide in `0..=100` percentage coordinates.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SlideShape {
    pub id: String,
    pub kind: SlideShapeKind,
    pub x: f64,
    pub y: f64,
    pub color: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub width: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub height: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rotation: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub font_size: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bold: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub align: Option<SlideTextAlign>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub media_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub paragraphs: Option<Vec<SlideTextParagraph>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub table: Option<SlideTableData>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub chart: Option<SlideChartData>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stroke_width: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub opacity: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub media_url: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub crop: Option<SlideImageCrop>,
}

/// One slide page in a presentation.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PptxSlide {
    pub title: String,
    #[serde(default)]
    pub body: String,
    #[serde(default)]
    pub background: String,
    #[serde(default)]
    pub layout: SlideLayout,
    #[serde(default)]
    pub notes: String,
    #[serde(default)]
    pub hidden: bool,
    #[serde(default)]
    pub shapes: Vec<SlideShape>,
}

/// Options for [`export_slides_to_pptx_with_options`].
#[derive(Debug, Clone, Default)]
pub struct ExportPptxOptions {
    pub title: Option<String>,
    pub timestamp: Option<String>,
    pub theme: SlideTheme,
    pub media: BTreeMap<String, SlideMediaAsset>,
    pub compression: CompressionMode,
}

/// Result of importing a `.pptx` file.
#[derive(Debug, Clone, PartialEq)]
pub struct PptxImportResult {
    pub pages: Vec<PptxSlide>,
    pub shape_count: usize,
    pub warnings: Vec<String>,
    pub media: BTreeMap<String, SlideMediaAsset>,
}

/// Options for [`render_slide_svg`].
#[derive(Debug, Clone)]
pub struct SlideSvgOptions {
    pub width: u32,
    pub height: u32,
    pub theme: SlideTheme,
    pub media: BTreeMap<String, SlideMediaAsset>,
}

impl Default for SlideSvgOptions {
    fn default() -> Self {
        Self {
            width: 1280,
            height: 720,
            theme: SlideTheme::default(),
            media: BTreeMap::new(),
        }
    }
}

fn is_false(b: &bool) -> bool {
    !*b
}

fn clamp(value: f64, min: f64, max: f64) -> f64 {
    if !value.is_finite() {
        min
    } else {
        value.clamp(min, max)
    }
}

fn round2(value: f64) -> f64 {
    (value * 100.0).round() / 100.0
}

fn normalize_hex6(raw: Option<&str>) -> Option<String> {
    let trimmed = raw?.trim().trim_start_matches('#');
    if !trimmed.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    if trimmed.len() == 6 {
        Some(trimmed.to_ascii_uppercase())
    } else if trimmed.len() == 3 {
        let mut out = String::with_capacity(6);
        for c in trimmed.chars() {
            let up = c.to_ascii_uppercase();
            out.push(up);
            out.push(up);
        }
        Some(out)
    } else {
        None
    }
}

fn parse_hex_rgb(color: &str) -> Option<(u8, u8, u8)> {
    let hex = normalize_hex6(Some(color))?;
    let r = u8::from_str_radix(&hex[0..2], 16).ok()?;
    let g = u8::from_str_radix(&hex[2..4], 16).ok()?;
    let b = u8::from_str_radix(&hex[4..6], 16).ok()?;
    Some((r, g, b))
}

fn is_dark_color(color: &str) -> bool {
    let Some((r, g, b)) = parse_hex_rgb(color) else {
        return false;
    };
    0.299 * (r as f64) + 0.587 * (g as f64) + 0.114 * (b as f64) < 135.0
}

fn pct_to_emu_x(pct: f64) -> i64 {
    ((clamp(pct, 0.0, 100.0) / 100.0) * SLIDE_CX as f64).round() as i64
}

fn pct_to_emu_y(pct: f64) -> i64 {
    ((clamp(pct, 0.0, 100.0) / 100.0) * SLIDE_CY as f64).round() as i64
}

fn build_paragraphs_xml(
    text: &str,
    font_size_pt: f64,
    bold: bool,
    color_hex: &str,
    align: &str,
) -> String {
    let sz = (clamp(font_size_pt, 8.0, 120.0) * 100.0).round() as i64;
    let b_attr = if bold { r#" b="1""# } else { "" };
    text.replace("\r\n", "\n")
        .split('\n')
        .map(|line| {
            let content = if line.is_empty() {
                format!(r#"<a:endParaRPr lang="zh-CN" sz="{sz}"{b_attr}/>"#)
            } else {
                format!(
                    r#"<a:r><a:rPr lang="zh-CN" sz="{sz}"{b_attr} dirty="0"><a:solidFill><a:srgbClr val="{color_hex}"/></a:solidFill></a:rPr><a:t>{}</a:t></a:r>"#,
                    escape_xml(line)
                )
            };
            format!(r#"<a:p><a:pPr algn="{align}"/>{content}</a:p>"#)
        })
        .collect()
}

fn build_rich_paragraphs_xml(
    paragraphs: &[SlideTextParagraph],
    default_font_size_pt: f64,
    default_bold: bool,
    default_color_hex: &str,
    default_align: &str,
) -> String {
    paragraphs
        .iter()
        .map(|p| {
            let algn = p
                .align
                .map(SlideTextAlign::to_ooxml)
                .unwrap_or(default_align);
            let lvl_attr = match p.level {
                Some(l) if l > 0 => format!(r#" lvl="{}""#, l.min(8)),
                _ => String::new(),
            };
            let bu_xml = if p.bullet {
                r#"<a:buChar char="•"/>"#
            } else {
                ""
            };
            let runs_xml: String = p
                .runs
                .iter()
                .map(|r| {
                    let sz = (clamp(r.font_size.unwrap_or(default_font_size_pt), 8.0, 120.0)
                        * 100.0)
                        .round() as i64;
                    let b_attr = if r.bold.unwrap_or(default_bold) {
                        r#" b="1""#
                    } else {
                        ""
                    };
                    let i_attr = if r.italic.unwrap_or(false) {
                        r#" i="1""#
                    } else {
                        ""
                    };
                    let u_attr = if r.underline.unwrap_or(false) {
                        r#" u="sng""#
                    } else {
                        ""
                    };
                    let c_hex = normalize_hex6(r.color.as_deref())
                        .unwrap_or_else(|| default_color_hex.to_string());
                    format!(
                        r#"<a:r><a:rPr lang="zh-CN" sz="{sz}"{b_attr}{i_attr}{u_attr} dirty="0"><a:solidFill><a:srgbClr val="{c_hex}"/></a:solidFill></a:rPr><a:t>{}</a:t></a:r>"#,
                        escape_xml(&r.text)
                    )
                })
                .collect();
            let body = if runs_xml.is_empty() {
                let sz = (clamp(default_font_size_pt, 8.0, 120.0) * 100.0).round() as i64;
                format!(r#"<a:endParaRPr lang="zh-CN" sz="{sz}"/>"#)
            } else {
                runs_xml
            };
            format!(r#"<a:p><a:pPr algn="{algn}"{lvl_attr}>{bu_xml}</a:pPr>{body}</a:p>"#)
        })
        .collect()
}

#[allow(clippy::too_many_arguments)]
fn build_placeholder_xml(
    id: usize,
    name: &str,
    ph_type: &str,
    rect: (f64, f64, f64, f64),
    text: &str,
    font_size_pt: f64,
    bold: bool,
    color_hex: &str,
    align: &str,
) -> String {
    let x = pct_to_emu_x(rect.0);
    let y = pct_to_emu_y(rect.1);
    let cx = pct_to_emu_x(rect.2);
    let cy = pct_to_emu_y(rect.3);
    let ph_attr = match ph_type {
        "body" => r#" type="body" idx="1""#.to_string(),
        "subTitle" => r#" type="subTitle" idx="1""#.to_string(),
        other => format!(r#" type="{other}""#),
    };
    let paras = build_paragraphs_xml(text, font_size_pt, bold, color_hex, align);
    format!(
        r#"<p:sp><p:nvSpPr><p:cNvPr id="{id}" name="{}"/><p:cNvSpPr><a:spLocks noGrp="1"/></p:cNvSpPr><p:nvPr><p:ph{ph_attr}/></p:nvPr></p:nvSpPr><p:spPr><a:xfrm><a:off x="{x}" y="{y}"/><a:ext cx="{cx}" cy="{cy}"/></a:xfrm><a:prstGeom prst="rect"><a:avLst/></a:prstGeom><a:noFill/></p:spPr><p:txBody><a:bodyPr wrap="square"/><a:lstStyle/>{paras}</p:txBody></p:sp>"#,
        escape_xml(name)
    )
}

fn build_table_graphic_frame(
    id: usize,
    shape_id: &str,
    table: &SlideTableData,
    x: i64,
    y: i64,
    cx: i64,
    cy: i64,
) -> String {
    let empty_row = vec![String::new()];
    let rows: &[Vec<String>] = if table.rows.is_empty() {
        std::slice::from_ref(&empty_row)
    } else {
        &table.rows
    };
    let col_count = rows.iter().map(Vec::len).max().unwrap_or(1).max(1);
    let col_w = (cx / col_count as i64).max(1);
    let row_h = (cy / rows.len() as i64).max(1);
    let header_fill = normalize_hex6(table.header_fill.as_deref())
        .unwrap_or_else(|| "3370FF".to_string());
    let grid_cols: String = (0..col_count)
        .map(|_| format!(r#"<a:gridCol w="{col_w}"/>"#))
        .collect();
    let trs: String = rows
        .iter()
        .enumerate()
        .map(|(r_idx, row)| {
            let is_header = table.header_row && r_idx == 0;
            let tcs: String = (0..col_count)
                .map(|c_idx| {
                    let cell_text = row.get(c_idx).map(String::as_str).unwrap_or("");
                    let fill_hex = if is_header {
                        header_fill.as_str()
                    } else if r_idx % 2 == 1 {
                        "F5F7FB"
                    } else {
                        "FFFFFF"
                    };
                    let txt_color = if is_header { "FFFFFF" } else { "1F2329" };
                    let paras = build_paragraphs_xml(cell_text, 14.0, is_header, txt_color, "l");
                    format!(
                        r#"<a:tc><a:txBody><a:bodyPr/><a:lstStyle/>{paras}</a:txBody><a:tcPr><a:solidFill><a:srgbClr val="{fill_hex}"/></a:solidFill></a:tcPr></a:tc>"#
                    )
                })
                .collect();
            format!(r#"<a:tr h="{row_h}">{tcs}</a:tr>"#)
        })
        .collect();

    format!(
        r#"<p:graphicFrame><p:nvGraphicFramePr><p:cNvPr id="{id}" name="{}"/><p:cNvGraphicFramePr><a:graphicFrameLocks noGrp="1"/></p:cNvGraphicFramePr><p:nvPr/></p:nvGraphicFramePr><p:xfrm><a:off x="{x}" y="{y}"/><a:ext cx="{cx}" cy="{cy}"/></p:xfrm><a:graphic><a:graphicData uri="http://schemas.openxmlformats.org/drawingml/2006/table"><a:tbl><a:tblPr firstRow="{}" bandRow="1"/><a:tblGrid>{grid_cols}</a:tblGrid>{trs}</a:tbl></a:graphicData></a:graphic></p:graphicFrame>"#,
        escape_xml(shape_id),
        if table.header_row { "1" } else { "0" }
    )
}

fn media_ext_for_mime(mime: &str) -> (&'static str, &'static str) {
    match mime {
        "image/jpeg" | "image/jpg" => ("jpeg", "image/jpeg"),
        "image/svg+xml" => ("svg", "image/svg+xml"),
        "image/webp" => ("webp", "image/webp"),
        _ => ("png", "image/png"),
    }
}

fn mime_for_media_path(path: &str) -> &'static str {
    let lower = path.to_ascii_lowercase();
    if lower.ends_with(".jpg") || lower.ends_with(".jpeg") {
        "image/jpeg"
    } else if lower.ends_with(".svg") {
        "image/svg+xml"
    } else if lower.ends_with(".webp") {
        "image/webp"
    } else {
        "image/png"
    }
}

struct MediaCollector<'a> {
    media_map: &'a BTreeMap<String, SlideMediaAsset>,
    written: &'a mut HashMap<String, String>,
    entries: &'a mut Vec<ZipEntryInput>,
    ct_defaults: &'a mut BTreeMap<String, String>,
    media_seq: &'a mut usize,
    slide_rels: &'a mut Vec<String>,
    next_rel_id: &'a mut usize,
}

impl<'a> MediaCollector<'a> {
    fn add_image(&mut self, media_id: &str) -> Option<String> {
        let asset = self.media_map.get(media_id)?;
        let target_rel = if let Some(existing) = self.written.get(&asset.id) {
            existing.clone()
        } else {
            *self.media_seq += 1;
            let (ext, ct) = media_ext_for_mime(&asset.mime_type);
            self.ct_defaults.insert(ext.to_string(), ct.to_string());
            let file_name = format!("image{}.{ext}", *self.media_seq);
            self.entries.push(ZipEntryInput::new(
                format!("ppt/media/{file_name}"),
                asset.data.clone(),
            ));
            let rel = format!("../media/{file_name}");
            self.written.insert(asset.id.clone(), rel.clone());
            rel
        };
        let rid = format!("rId{}", *self.next_rel_id);
        *self.next_rel_id += 1;
        self.slide_rels.push(format!(
            r#"<Relationship Id="{rid}" Type="{REL_IMAGE}" Target="{target_rel}"/>"#
        ));
        Some(rid)
    }
}

fn build_shape_xml(
    id: usize,
    shape: &SlideShape,
    collector: &mut MediaCollector<'_>,
) -> String {
    let w_pct = clamp(shape.width.unwrap_or(16.0), 5.0, 100.0);
    let h_pct = clamp(shape.height.unwrap_or(20.0), 5.0, 100.0);
    let x_pct = clamp(shape.x, 0.0, 100.0 - w_pct);
    let y_pct = clamp(shape.y, 0.0, 100.0 - h_pct);
    let x = pct_to_emu_x(x_pct);
    let y = pct_to_emu_y(y_pct);
    let cx = pct_to_emu_x(w_pct);
    let cy = pct_to_emu_y(h_pct);
    let rot_deg = ((shape.rotation.unwrap_or(0.0).round() as i64 % 360) + 360) % 360;
    let rot_attr = if rot_deg != 0 {
        format!(r#" rot="{}""#, rot_deg * 60_000)
    } else {
        String::new()
    };
    let color_hex = normalize_hex6(Some(&shape.color)).unwrap_or_else(|| "3370FF".to_string());

    if shape.kind == SlideShapeKind::Image {
        let Some(rid) = shape
            .media_id
            .as_deref()
            .and_then(|mid| collector.add_image(mid))
        else {
            return String::new();
        };
        let src_rect = match shape.crop {
            Some(c)
                if c.x.is_finite()
                    && c.y.is_finite()
                    && c.w.is_finite()
                    && c.h.is_finite()
                    && c.x >= 0.0
                    && c.y >= 0.0
                    && c.w > 0.0
                    && c.h > 0.0
                    && c.x + c.w <= 1.001
                    && c.y + c.h <= 1.001
                    && (c.x > 0.0 || c.y > 0.0 || c.w < 1.0 || c.h < 1.0) =>
            {
                let l = (clamp(c.x, 0.0, 1.0) * 100_000.0).round() as i64;
                let t = (clamp(c.y, 0.0, 1.0) * 100_000.0).round() as i64;
                let r = (clamp(1.0 - c.x - c.w, 0.0, 1.0) * 100_000.0).round() as i64;
                let b = (clamp(1.0 - c.y - c.h, 0.0, 1.0) * 100_000.0).round() as i64;
                format!(r#"<a:srcRect l="{l}" t="{t}" r="{r}" b="{b}"/>"#)
            }
            _ => String::new(),
        };
        return format!(
            r#"<p:pic><p:nvPicPr><p:cNvPr id="{id}" name="{}"/><p:cNvPicPr><a:picLocks noChangeAspect="1"/></p:cNvPicPr><p:nvPr/></p:nvPicPr><p:blipFill><a:blip r:embed="{rid}"/>{src_rect}<a:stretch><a:fillRect/></a:stretch></p:blipFill><p:spPr><a:xfrm{rot_attr}><a:off x="{x}" y="{y}"/><a:ext cx="{cx}" cy="{cy}"/></a:xfrm><a:prstGeom prst="rect"><a:avLst/></a:prstGeom></p:spPr></p:pic>"#,
            escape_xml(&shape.id)
        );
    }

    if shape.kind == SlideShapeKind::Video || shape.kind == SlideShapeKind::Audio {
        let is_video = shape.kind == SlideShapeKind::Video;
        let fill_hex = if is_video { "1F2329" } else { "F0F5FF" };
        let text_hex = if is_video { "FFFFFF" } else { "1F2329" };
        let label = match (is_video, &shape.media_url) {
            (true, Some(u)) => format!("[Video] {u}"),
            (true, None) => "[Video]".to_string(),
            (false, Some(u)) => format!("[Audio] {u}"),
            (false, None) => "[Audio]".to_string(),
        };
        let trunc: String = label.chars().take(200).collect();
        let paras = build_paragraphs_xml(&trunc, 14.0, true, text_hex, "ctr");
        return format!(
            r#"<p:sp><p:nvSpPr><p:cNvPr id="{id}" name="{}"/><p:cNvSpPr/><p:nvPr/></p:nvSpPr><p:spPr><a:xfrm{rot_attr}><a:off x="{x}" y="{y}"/><a:ext cx="{cx}" cy="{cy}"/></a:xfrm><a:prstGeom prst="roundRect"><a:avLst/></a:prstGeom><a:solidFill><a:srgbClr val="{fill_hex}"/></a:solidFill><a:ln w="12700"><a:solidFill><a:srgbClr val="{color_hex}"/></a:solidFill></a:ln></p:spPr><p:txBody><a:bodyPr wrap="square" anchor="ctr"/><a:lstStyle/>{paras}</p:txBody></p:sp>"#,
            escape_xml(&shape.id)
        );
    }

    if shape.kind == SlideShapeKind::Table {
        if let Some(ref tbl) = shape.table {
            return build_table_graphic_frame(id, &shape.id, tbl, x, y, cx, cy);
        }
    }

    if shape.kind == SlideShapeKind::Chart {
        if let Some(ref chart) = shape.chart {
            let mut rows = Vec::with_capacity(chart.categories.len() + 1);
            let mut hdr = vec![chart.title.clone().unwrap_or_else(|| "Category".to_string())];
            hdr.extend(chart.series.iter().map(|s| s.name.clone()));
            rows.push(hdr);
            for (idx, cat) in chart.categories.iter().enumerate() {
                let mut r = vec![cat.clone()];
                for s in &chart.series {
                    r.push(s.values.get(idx).copied().unwrap_or(0.0).to_string());
                }
                rows.push(r);
            }
            let tbl = SlideTableData {
                rows,
                header_row: true,
                header_fill: Some(color_hex),
                border_color: None,
            };
            return build_table_graphic_frame(id, &shape.id, &tbl, x, y, cx, cy);
        }
    }

    if shape.kind.is_line() {
        let head_end = if shape.kind == SlideShapeKind::LineDoubleArrow {
            r#"<a:headEnd type="arrow" w="med" len="med"/>"#
        } else {
            ""
        };
        let tail_end = match shape.kind {
            SlideShapeKind::LineArrow | SlideShapeKind::LineDoubleArrow => {
                r#"<a:tailEnd type="arrow" w="med" len="med"/>"#
            }
            SlideShapeKind::LineArrowFilled => r#"<a:tailEnd type="triangle" w="med" len="med"/>"#,
            SlideShapeKind::LineDot => r#"<a:tailEnd type="oval" w="med" len="med"/>"#,
            _ => "",
        };
        return format!(
            r#"<p:cxnSp><p:nvCxnSpPr><p:cNvPr id="{id}" name="{}"/><p:cNvCxnSpPr/><p:nvPr/></p:nvCxnSpPr><p:spPr><a:xfrm{rot_attr}><a:off x="{x}" y="{y}"/><a:ext cx="{cx}" cy="{cy}"/></a:xfrm><a:prstGeom prst="line"><a:avLst/></a:prstGeom><a:ln w="28575"><a:solidFill><a:srgbClr val="{color_hex}"/></a:solidFill>{head_end}{tail_end}</a:ln></p:spPr></p:cxnSp>"#,
            escape_xml(&shape.id)
        );
    }

    if shape.kind == SlideShapeKind::Text {
        let align = shape.align.unwrap_or_default().to_ooxml();
        let font_size = clamp(shape.font_size.unwrap_or(24.0), 12.0, 96.0);
        let bold = shape.bold.unwrap_or(false);
        let body_xml = match &shape.paragraphs {
            Some(ps) if !ps.is_empty() => {
                build_rich_paragraphs_xml(ps, font_size, bold, &color_hex, align)
            }
            _ => build_paragraphs_xml(
                shape.text.as_deref().unwrap_or(""),
                font_size,
                bold,
                &color_hex,
                align,
            ),
        };
        return format!(
            r#"<p:sp><p:nvSpPr><p:cNvPr id="{id}" name="{}"/><p:cNvSpPr txBox="1"/><p:nvPr/></p:nvSpPr><p:spPr><a:xfrm{rot_attr}><a:off x="{x}" y="{y}"/><a:ext cx="{cx}" cy="{cy}"/></a:xfrm><a:prstGeom prst="rect"><a:avLst/></a:prstGeom><a:noFill/></p:spPr><p:txBody><a:bodyPr wrap="square"/><a:lstStyle/>{body_xml}</p:txBody></p:sp>"#,
            escape_xml(&shape.id)
        );
    }

    let prst = shape.kind.to_prst().unwrap_or("rect");
    format!(
        r#"<p:sp><p:nvSpPr><p:cNvPr id="{id}" name="{}"/><p:cNvSpPr/><p:nvPr/></p:nvSpPr><p:spPr><a:xfrm{rot_attr}><a:off x="{x}" y="{y}"/><a:ext cx="{cx}" cy="{cy}"/></a:xfrm><a:prstGeom prst="{prst}"><a:avLst/></a:prstGeom><a:solidFill><a:srgbClr val="{color_hex}"/></a:solidFill><a:ln><a:noFill/></a:ln></p:spPr><p:txBody><a:bodyPr rtlCol="0" anchor="ctr"/><a:lstStyle/><a:p><a:pPr algn="ctr"/><a:endParaRPr lang="zh-CN"/></a:p></p:txBody></p:sp>"#,
        escape_xml(&shape.id)
    )
}

fn build_slide_xml(page: &PptxSlide, collector: &mut MediaCollector<'_>) -> String {
    let bg_hex = normalize_hex6(Some(&page.background));
    let dark = bg_hex.as_deref().is_some_and(is_dark_color);
    let title_color = if dark { "FFFFFF" } else { "1F2329" };
    let body_color = if dark { "E5E7EB" } else { "374151" };
    let show_attr = if page.hidden { r#" show="0""# } else { "" };
    let bg_xml = match &bg_hex {
        Some(hex) => format!(
            r#"<p:bg><p:bgPr><a:solidFill><a:srgbClr val="{hex}"/></a:solidFill><a:effectLst/></p:bgPr></p:bg>"#
        ),
        None => String::new(),
    };

    let mut next_id = 2usize;
    let mut nodes = String::new();
    match page.layout {
        SlideLayout::Title => {
            nodes.push_str(&build_placeholder_xml(
                next_id,
                "Title",
                "ctrTitle",
                (8.0, 28.0, 84.0, 20.0),
                &page.title,
                40.0,
                true,
                title_color,
                "ctr",
            ));
            next_id += 1;
            if !page.body.is_empty() {
                nodes.push_str(&build_placeholder_xml(
                    next_id,
                    "Subtitle",
                    "subTitle",
                    (12.0, 52.0, 76.0, 24.0),
                    &page.body,
                    20.0,
                    false,
                    body_color,
                    "ctr",
                ));
                next_id += 1;
            }
        }
        SlideLayout::BlankTitle => {
            nodes.push_str(&build_placeholder_xml(
                next_id,
                "Title",
                "title",
                (6.0, 7.0, 88.0, 14.0),
                &page.title,
                30.0,
                true,
                title_color,
                "l",
            ));
            next_id += 1;
            if !page.body.is_empty() {
                nodes.push_str(&build_placeholder_xml(
                    next_id,
                    "Body",
                    "body",
                    (6.0, 24.0, 88.0, 66.0),
                    &page.body,
                    18.0,
                    false,
                    body_color,
                    "l",
                ));
                next_id += 1;
            }
        }
        SlideLayout::Blank => {
            if !page.title.is_empty() {
                nodes.push_str(&build_placeholder_xml(
                    next_id,
                    "Title",
                    "title",
                    (6.0, 7.0, 88.0, 14.0),
                    &page.title,
                    30.0,
                    true,
                    title_color,
                    "l",
                ));
                next_id += 1;
            }
            if !page.body.is_empty() {
                nodes.push_str(&build_placeholder_xml(
                    next_id,
                    "Body",
                    "body",
                    (6.0, 24.0, 88.0, 66.0),
                    &page.body,
                    18.0,
                    false,
                    body_color,
                    "l",
                ));
                next_id += 1;
            }
        }
        SlideLayout::Default => {
            nodes.push_str(&build_placeholder_xml(
                next_id,
                "Title",
                "title",
                (6.0, 7.0, 88.0, 14.0),
                &page.title,
                30.0,
                true,
                title_color,
                "l",
            ));
            next_id += 1;
            nodes.push_str(&build_placeholder_xml(
                next_id,
                "Body",
                "body",
                (6.0, 24.0, 88.0, 66.0),
                &page.body,
                18.0,
                false,
                body_color,
                "l",
            ));
            next_id += 1;
        }
    }

    for shape in &page.shapes {
        let xml = build_shape_xml(next_id, shape, collector);
        next_id += 1;
        nodes.push_str(&xml);
    }

    format!(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><p:sld xmlns:a="{NS_A}" xmlns:r="{NS_R}" xmlns:p="{NS_P}"{show_attr}><p:cSld>{bg_xml}<p:spTree><p:nvGrpSpPr><p:cNvPr id="1" name=""/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr><p:grpSpPr><a:xfrm><a:off x="0" y="0"/><a:ext cx="0" cy="0"/><a:chOff x="0" y="0"/><a:chExt cx="0" cy="0"/></a:xfrm></p:grpSpPr>{nodes}</p:spTree></p:cSld><p:clrMapOvr><a:masterClrMapping/></p:clrMapOvr></p:sld>"#
    )
}

fn build_notes_xml(notes: &str) -> String {
    let paras = build_paragraphs_xml(notes, 12.0, false, "1F2329", "l");
    format!(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><p:notes xmlns:a="{NS_A}" xmlns:r="{NS_R}" xmlns:p="{NS_P}"><p:cSld><p:spTree><p:nvGrpSpPr><p:cNvPr id="1" name=""/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr><p:grpSpPr><a:xfrm><a:off x="0" y="0"/><a:ext cx="0" cy="0"/><a:chOff x="0" y="0"/><a:chExt cx="0" cy="0"/></a:xfrm></p:grpSpPr><p:sp><p:nvSpPr><p:cNvPr id="2" name="Notes Placeholder"/><p:cNvSpPr><a:spLocks noGrp="1"/></p:cNvSpPr><p:nvPr><p:ph type="body" idx="1"/></p:nvPr></p:nvSpPr><p:spPr><a:xfrm><a:off x="685800" y="4343400"/><a:ext cx="5486400" cy="4114800"/></a:xfrm><a:prstGeom prst="rect"><a:avLst/></a:prstGeom></p:spPr><p:txBody><a:bodyPr/><a:lstStyle/>{paras}</p:txBody></p:sp></p:spTree></p:cSld><p:clrMapOvr><a:masterClrMapping/></p:clrMapOvr></p:notes>"#
    )
}

fn build_theme_xml(theme: &SlideTheme) -> String {
    let dk1 = normalize_hex6(Some(&theme.text_dark)).unwrap_or_else(|| "1F2329".to_string());
    let lt1 = normalize_hex6(Some(&theme.background)).unwrap_or_else(|| "FFFFFF".to_string());
    let accent1 = normalize_hex6(Some(&theme.primary)).unwrap_or_else(|| "3370FF".to_string());
    let accent2 = normalize_hex6(Some(&theme.secondary)).unwrap_or_else(|| "00B42A".to_string());
    let accent3 = normalize_hex6(Some(&theme.accent)).unwrap_or_else(|| "FF7D00".to_string());
    format!(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><a:theme xmlns:a="{NS_A}" name="{}"><a:themeElements><a:clrScheme name="OpenLark"><a:dk1><a:srgbClr val="{dk1}"/></a:dk1><a:lt1><a:srgbClr val="{lt1}"/></a:lt1><a:dk2><a:srgbClr val="374151"/></a:dk2><a:lt2><a:srgbClr val="F5F7FB"/></a:lt2><a:accent1><a:srgbClr val="{accent1}"/></a:accent1><a:accent2><a:srgbClr val="{accent2}"/></a:accent2><a:accent3><a:srgbClr val="{accent3}"/></a:accent3><a:accent4><a:srgbClr val="F53F3F"/></a:accent4><a:accent5><a:srgbClr val="722ED1"/></a:accent5><a:accent6><a:srgbClr val="14C9C9"/></a:accent6><a:hlink><a:srgbClr val="{accent1}"/></a:hlink><a:folHlink><a:srgbClr val="722ED1"/></a:folHlink></a:clrScheme><a:fontScheme name="OpenLark"><a:majorFont><a:latin typeface="Calibri"/><a:ea typeface="PingFang SC"/><a:cs typeface=""/></a:majorFont><a:minorFont><a:latin typeface="Calibri"/><a:ea typeface="PingFang SC"/><a:cs typeface=""/></a:minorFont></a:fontScheme><a:fmtScheme name="OpenLark"><a:fillStyleLst><a:solidFill><a:schemeClr val="phClr"/></a:solidFill><a:solidFill><a:schemeClr val="phClr"/></a:solidFill><a:solidFill><a:schemeClr val="phClr"/></a:solidFill></a:fillStyleLst><a:lnStyleLst><a:ln w="9525"><a:solidFill><a:schemeClr val="phClr"/></a:solidFill></a:ln><a:ln w="25400"><a:solidFill><a:schemeClr val="phClr"/></a:solidFill></a:ln><a:ln w="38100"><a:solidFill><a:schemeClr val="phClr"/></a:solidFill></a:ln></a:lnStyleLst><a:effectStyleLst><a:effectStyle><a:effectLst/></a:effectStyle><a:effectStyle><a:effectLst/></a:effectStyle><a:effectStyle><a:effectLst/></a:effectStyle></a:effectStyleLst><a:bgFillStyleLst><a:solidFill><a:schemeClr val="phClr"/></a:solidFill><a:solidFill><a:schemeClr val="phClr"/></a:solidFill><a:solidFill><a:schemeClr val="phClr"/></a:solidFill></a:bgFillStyleLst></a:fmtScheme></a:themeElements></a:theme>"#,
        escape_xml(&theme.name)
    )
}

/// Export slides into a standard 16:9 `.pptx` byte vector with default options.
pub fn export_slides_to_pptx(pages: &[PptxSlide]) -> Result<Vec<u8>> {
    export_slides_to_pptx_with_options(pages, &ExportPptxOptions::default())
}

/// Export slides into a standard 16:9 `.pptx` byte vector with explicit options.
pub fn export_slides_to_pptx_with_options(
    pages: &[PptxSlide],
    options: &ExportPptxOptions,
) -> Result<Vec<u8>> {
    let default_page = PptxSlide::default();
    let safe_pages: &[PptxSlide] = if pages.is_empty() {
        std::slice::from_ref(&default_page)
    } else {
        pages
    };
    let title = options
        .title
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("Presentation");
    let now = options
        .timestamp
        .as_deref()
        .unwrap_or("2026-01-01T00:00:00Z");

    let mut ct_defaults = BTreeMap::from([
        (
            "rels".to_string(),
            "application/vnd.openxmlformats-package.relationships+xml".to_string(),
        ),
        ("xml".to_string(), "application/xml".to_string()),
    ]);
    let mut ct_overrides = vec![
        r#"<Override PartName="/ppt/presentation.xml" ContentType="application/vnd.openxmlformats-officedocument.presentationml.presentation.main+xml"/>"#.to_string(),
        r#"<Override PartName="/ppt/slideMasters/slideMaster1.xml" ContentType="application/vnd.openxmlformats-officedocument.presentationml.slideMaster+xml"/>"#.to_string(),
        r#"<Override PartName="/ppt/slideLayouts/slideLayout1.xml" ContentType="application/vnd.openxmlformats-officedocument.presentationml.slideLayout+xml"/>"#.to_string(),
        r#"<Override PartName="/ppt/theme/theme1.xml" ContentType="application/vnd.openxmlformats-officedocument.theme+xml"/>"#.to_string(),
        r#"<Override PartName="/docProps/core.xml" ContentType="application/vnd.openxmlformats-package.core-properties+xml"/>"#.to_string(),
    ];

    let mut pres_rels = vec![format!(
        r#"<Relationship Id="rId1" Type="{REL_SLIDE_MASTER}" Target="slideMasters/slideMaster1.xml"/>"#
    )];
    let mut sld_id_lst = Vec::new();
    let mut tail_entries = Vec::new();
    let mut written_media = HashMap::new();
    let mut media_seq = 0usize;

    for (i, page) in safe_pages.iter().enumerate() {
        let idx = i + 1;
        let rid = format!("rId{}", idx + 1);
        let sld_id = 256 + i;
        pres_rels.push(format!(
            r#"<Relationship Id="{rid}" Type="{REL_SLIDE}" Target="slides/slide{idx}.xml"/>"#
        ));
        sld_id_lst.push(format!(r#"<p:sldId id="{sld_id}" r:id="{rid}"/>"#));
        ct_overrides.push(format!(
            r#"<Override PartName="/ppt/slides/slide{idx}.xml" ContentType="application/vnd.openxmlformats-officedocument.presentationml.slide+xml"/>"#
        ));

        let mut slide_rels = vec![format!(
            r#"<Relationship Id="rId1" Type="{REL_SLIDE_LAYOUT}" Target="../slideLayouts/slideLayout1.xml"/>"#
        )];
        let mut next_slide_rel_id = 2usize;

        if !page.notes.trim().is_empty() {
            let notes_rid = format!("rId{next_slide_rel_id}");
            next_slide_rel_id += 1;
            slide_rels.push(format!(
                r#"<Relationship Id="{notes_rid}" Type="{REL_NOTES_SLIDE}" Target="../notesSlides/notesSlide{idx}.xml"/>"#
            ));
            ct_overrides.push(format!(
                r#"<Override PartName="/ppt/notesSlides/notesSlide{idx}.xml" ContentType="application/vnd.openxmlformats-officedocument.presentationml.notesSlide+xml"/>"#
            ));
            tail_entries.push(ZipEntryInput::new(
                format!("ppt/notesSlides/notesSlide{idx}.xml"),
                build_notes_xml(&page.notes).into_bytes(),
            ));
            tail_entries.push(ZipEntryInput::new(
                format!("ppt/notesSlides/_rels/notesSlide{idx}.xml.rels"),
                format!(
                    r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><Relationships xmlns="{NS_RELS}"><Relationship Id="rId1" Type="{REL_SLIDE}" Target="../slides/slide{idx}.xml"/></Relationships>"#
                )
                .into_bytes(),
            ));
        }

        let slide_xml = {
            let mut collector = MediaCollector {
                media_map: &options.media,
                written: &mut written_media,
                entries: &mut tail_entries,
                ct_defaults: &mut ct_defaults,
                media_seq: &mut media_seq,
                slide_rels: &mut slide_rels,
                next_rel_id: &mut next_slide_rel_id,
            };
            build_slide_xml(page, &mut collector)
        };
        tail_entries.push(ZipEntryInput::new(
            format!("ppt/slides/slide{idx}.xml"),
            slide_xml.into_bytes(),
        ));
        tail_entries.push(ZipEntryInput::new(
            format!("ppt/slides/_rels/slide{idx}.xml.rels"),
            format!(
                r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><Relationships xmlns="{NS_RELS}">{}</Relationships>"#,
                slide_rels.join("")
            )
            .into_bytes(),
        ));
    }

    let default_tags: String = ct_defaults
        .iter()
        .map(|(ext, ct)| format!(r#"<Default Extension="{ext}" ContentType="{ct}"/>"#))
        .collect();

    let mut entries = vec![
        ZipEntryInput::new(
            "[Content_Types].xml",
            format!(
                r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><Types xmlns="{NS_CT}">{default_tags}{}</Types>"#,
                ct_overrides.join("")
            )
            .into_bytes(),
        ),
        ZipEntryInput::new(
            "_rels/.rels",
            format!(
                r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><Relationships xmlns="{NS_RELS}"><Relationship Id="rId1" Type="{REL_OFFICE_DOC}" Target="ppt/presentation.xml"/><Relationship Id="rId2" Type="{REL_CORE_PROPS}" Target="docProps/core.xml"/></Relationships>"#
            )
            .into_bytes(),
        ),
        ZipEntryInput::new(
            "docProps/core.xml",
            format!(
                r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><cp:coreProperties xmlns:cp="http://schemas.openxmlformats.org/package/2006/metadata/core-properties" xmlns:dc="http://purl.org/dc/elements/1.1/" xmlns:dcterms="http://purl.org/dc/terms/" xmlns:xsi="http://www.w3.org/2001/XMLSchema-instance"><dc:title>{}</dc:title><dcterms:created xsi:type="dcterms:W3CDTF">{now}</dcterms:created><dcterms:modified xsi:type="dcterms:W3CDTF">{now}</dcterms:modified></cp:coreProperties>"#,
                escape_xml(title)
            )
            .into_bytes(),
        ),
        ZipEntryInput::new(
            "ppt/presentation.xml",
            format!(
                r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><p:presentation xmlns:a="{NS_A}" xmlns:r="{NS_R}" xmlns:p="{NS_P}"><p:sldMasterIdLst><p:sldMasterId id="2147483648" r:id="rId1"/></p:sldMasterIdLst><p:sldIdLst>{}</p:sldIdLst><p:sldSz cx="{SLIDE_CX}" cy="{SLIDE_CY}" type="screen16x9"/><p:notesSz cx="{NOTES_CX}" cy="{NOTES_CY}"/></p:presentation>"#,
                sld_id_lst.join("")
            )
            .into_bytes(),
        ),
        ZipEntryInput::new(
            "ppt/_rels/presentation.xml.rels",
            format!(
                r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><Relationships xmlns="{NS_RELS}">{}</Relationships>"#,
                pres_rels.join("")
            )
            .into_bytes(),
        ),
        ZipEntryInput::new(
            "ppt/slideMasters/slideMaster1.xml",
            format!(
                r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><p:sldMaster xmlns:a="{NS_A}" xmlns:r="{NS_R}" xmlns:p="{NS_P}"><p:cSld><p:bg><p:bgPr><a:solidFill><a:srgbClr val="FFFFFF"/></a:solidFill><a:effectLst/></p:bgPr></p:bg><p:spTree><p:nvGrpSpPr><p:cNvPr id="1" name=""/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr><p:grpSpPr/></p:spTree></p:cSld><p:clrMap bg1="lt1" tx1="dk1" bg2="lt2" tx2="dk2" accent1="accent1" accent2="accent2" accent3="accent3" accent4="accent4" accent5="accent5" accent6="accent6" hlink="hlink" folHlink="folHlink"/><p:sldLayoutIdLst><p:sldLayoutId id="2147483649" r:id="rId1"/></p:sldLayoutIdLst></p:sldMaster>"#
            )
            .into_bytes(),
        ),
        ZipEntryInput::new(
            "ppt/slideMasters/_rels/slideMaster1.xml.rels",
            format!(
                r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><Relationships xmlns="{NS_RELS}"><Relationship Id="rId1" Type="{REL_SLIDE_LAYOUT}" Target="../slideLayouts/slideLayout1.xml"/><Relationship Id="rId2" Type="{REL_THEME}" Target="../theme/theme1.xml"/></Relationships>"#
            )
            .into_bytes(),
        ),
        ZipEntryInput::new(
            "ppt/slideLayouts/slideLayout1.xml",
            format!(
                r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><p:sldLayout xmlns:a="{NS_A}" xmlns:r="{NS_R}" xmlns:p="{NS_P}" type="blank" preserve="1"><p:cSld name="Blank"><p:spTree><p:nvGrpSpPr><p:cNvPr id="1" name=""/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr><p:grpSpPr/></p:spTree></p:cSld><p:clrMapOvr><a:masterClrMapping/></p:clrMapOvr></p:sldLayout>"#
            )
            .into_bytes(),
        ),
        ZipEntryInput::new(
            "ppt/slideLayouts/_rels/slideLayout1.xml.rels",
            format!(
                r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><Relationships xmlns="{NS_RELS}"><Relationship Id="rId1" Type="{REL_SLIDE_MASTER}" Target="../slideMasters/slideMaster1.xml"/></Relationships>"#
            )
            .into_bytes(),
        ),
        ZipEntryInput::new(
            "ppt/theme/theme1.xml",
            build_theme_xml(&options.theme).into_bytes(),
        ),
    ];
    entries.extend(tail_entries);

    create_zip_with_options(
        &entries,
        ZipCreateOptions {
            compression: options.compression,
            ..Default::default()
        },
    )
}

// ---------- PPTX import ----------

fn resolve_rel_target(base_path: &str, target: &str) -> String {
    let clean = target.replace('\\', "/");
    if let Some(stripped) = clean.strip_prefix('/') {
        return stripped.to_string();
    }
    let mut parts: Vec<&str> = base_path.split('/').collect();
    parts.pop();
    for seg in clean.split('/') {
        if seg.is_empty() || seg == "." {
            continue;
        }
        if seg == ".." {
            parts.pop();
        } else {
            parts.push(seg);
        }
    }
    parts.join("/")
}

fn rels_path_for(part: &str) -> String {
    match part.rsplit_once('/') {
        Some((dir, file)) => format!("{dir}/_rels/{file}.rels"),
        None => format!("_rels/{part}.rels"),
    }
}

fn extract_solid_color(parent: Option<&XmlElement>) -> Option<String> {
    let solid = child(parent, "a:solidFill");
    let srgb = child(solid, "a:srgbClr");
    let hex = normalize_hex6(srgb.and_then(|e| e.attr("val")))?;
    Some(format!("#{}", hex.to_ascii_lowercase()))
}

struct ExtractedTx {
    text: String,
    font_size: Option<f64>,
    bold: Option<bool>,
    align: Option<SlideTextAlign>,
    color: Option<String>,
}

fn extract_tx_body(tx_body: Option<&XmlElement>) -> ExtractedTx {
    let Some(tb) = tx_body else {
        return ExtractedTx {
            text: String::new(),
            font_size: None,
            bold: None,
            align: None,
            color: None,
        };
    };
    let mut lines = Vec::new();
    let mut font_size = None;
    let mut bold = None;
    let mut align = None;
    let mut color = None;

    for p in children(Some(tb), Some("a:p")) {
        if align.is_none() {
            if let Some(algn) = child(Some(p), "a:pPr").and_then(|e| e.attr("algn")) {
                align = Some(SlideTextAlign::from_ooxml(Some(algn)));
            }
        }
        let mut line = String::new();
        for c in &p.children {
            let XmlNode::Element(el) = c else {
                continue;
            };
            if el.name == "a:r" || el.name == "a:fld" {
                if let Some(r_pr) = child(Some(el), "a:rPr") {
                    if font_size.is_none() {
                        if let Some(sz) = r_pr.attr("sz").and_then(|s| s.parse::<f64>().ok()) {
                            if sz > 0.0 {
                                font_size = Some(clamp((sz / 100.0).round(), 12.0, 96.0));
                            }
                        }
                    }
                    if bold.is_none() {
                        if let Some(b) = r_pr.attr("b") {
                            bold = Some(b == "1" || b == "true");
                        }
                    }
                    if color.is_none() {
                        color = extract_solid_color(Some(r_pr));
                    }
                }
                if let Some(t) = child(Some(el), "a:t") {
                    line.push_str(&text_content(t));
                }
            } else if el.name == "a:br" {
                line.push('\n');
            }
        }
        lines.push(line);
    }

    ExtractedTx {
        text: lines.join("\n"),
        font_size,
        bold,
        align,
        color,
    }
}

fn parse_xfrm(xfrm: Option<&XmlElement>, slide_cx: f64, slide_cy: f64) -> Option<(f64, f64, f64, f64, f64)> {
    let off = child(xfrm, "a:off")?;
    let ext = child(xfrm, "a:ext")?;
    let raw_x: f64 = off.attr("x")?.parse().ok()?;
    let raw_y: f64 = off.attr("y")?.parse().ok()?;
    let raw_cx: f64 = ext.attr("cx")?.parse().ok()?;
    let raw_cy: f64 = ext.attr("cy")?.parse().ok()?;
    if !raw_x.is_finite() || !raw_y.is_finite() || !raw_cx.is_finite() || !raw_cy.is_finite() {
        return None;
    }
    let width = round2(clamp((raw_cx / slide_cx) * 100.0, 5.0, 100.0));
    let height = round2(clamp((raw_cy / slide_cy) * 100.0, 5.0, 100.0));
    let x = round2(clamp((raw_x / slide_cx) * 100.0, 0.0, (100.0 - width).max(0.0)));
    let y = round2(clamp((raw_y / slide_cy) * 100.0, 0.0, (100.0 - height).max(0.0)));
    let raw_rot: f64 = xfrm
        .and_then(|e| e.attr("rot"))
        .and_then(|s| s.parse().ok())
        .unwrap_or(0.0);
    let rot = if raw_rot.is_finite() {
        (((raw_rot / 60_000.0).round() as i64 % 360) + 360) % 360
    } else {
        0
    } as f64;
    Some((x, y, width, height, rot))
}

fn parse_connector_kind(ln: Option<&XmlElement>) -> SlideShapeKind {
    let head = child(ln, "a:headEnd").and_then(|e| e.attr("type"));
    let tail = child(ln, "a:tailEnd").and_then(|e| e.attr("type"));
    let has_head = head.is_some_and(|t| t != "none");
    let has_tail = tail.is_some_and(|t| t != "none");
    if has_head && has_tail {
        SlideShapeKind::LineDoubleArrow
    } else if matches!(tail, Some("triangle" | "stealth")) {
        SlideShapeKind::LineArrowFilled
    } else if tail == Some("oval") {
        SlideShapeKind::LineDot
    } else if has_tail || has_head {
        SlideShapeKind::LineArrow
    } else {
        SlideShapeKind::Line
    }
}

/// Parse a `.pptx` archive into [`PptxImportResult`].
pub fn parse_pptx_to_slides(bytes: &[u8]) -> Result<PptxImportResult> {
    let entries = list_zip(bytes)?;
    let by_name: HashMap<String, ZipEntry> = entries
        .into_iter()
        .map(|e| (e.name.replace('\\', "/"), e))
        .collect();

    let read_xml = |path: &str| -> Result<Option<XmlElement>> {
        let Some(entry) = by_name.get(path) else {
            return Ok(None);
        };
        let raw = read_zip_entry(bytes, entry, MAX_XML_ENTRY_BYTES)?;
        let src = std::str::from_utf8(&raw)?;
        let parsed = parse_xml_with_options(
            src,
            XmlParseOptions {
                max_nodes: MAX_XML_NODES,
                max_depth: 512,
            },
        )?;
        Ok(Some(parsed))
    };

    let pres_xml = read_xml("ppt/presentation.xml")?
        .ok_or_else(|| CodecError::Pptx("missing ppt/presentation.xml".to_string()))?;
    let mut slide_cx = SLIDE_CX as f64;
    let mut slide_cy = SLIDE_CY as f64;
    if let Some(sld_sz) = child(Some(&pres_xml), "p:sldSz") {
        if let (Some(cx), Some(cy)) = (
            sld_sz.attr("cx").and_then(|s| s.parse::<f64>().ok()),
            sld_sz.attr("cy").and_then(|s| s.parse::<f64>().ok()),
        ) {
            if cx.is_finite() && cx > 0.0 && cy.is_finite() && cy > 0.0 {
                slide_cx = cx;
                slide_cy = cy;
            }
        }
    }

    let mut pres_rel_map = HashMap::new();
    if let Some(pres_rels) = read_xml("ppt/_rels/presentation.xml.rels")? {
        for rel in children(Some(&pres_rels), Some("Relationship")) {
            if let (Some(id), Some(target)) = (rel.attr("Id"), rel.attr("Target")) {
                pres_rel_map.insert(
                    id.to_string(),
                    resolve_rel_target("ppt/presentation.xml", target),
                );
            }
        }
    }

    let mut slide_paths = Vec::new();
    if let Some(sld_id_lst) = child(Some(&pres_xml), "p:sldIdLst") {
        for sld_id in children(Some(sld_id_lst), Some("p:sldId")) {
            if let Some(target) = sld_id
                .attr("r:id")
                .and_then(|rid| pres_rel_map.get(rid))
                .filter(|t| by_name.contains_key(*t))
            {
                slide_paths.push(target.clone());
            }
        }
    }
    if slide_paths.is_empty() {
        let mut fallback: Vec<(u32, String)> = by_name
            .keys()
            .filter_map(|name| {
                let lower = name.to_ascii_lowercase();
                let rest = lower.strip_prefix("ppt/slides/slide")?;
                let num_str = rest.strip_suffix(".xml")?;
                let n: u32 = num_str.parse().ok()?;
                Some((n, name.clone()))
            })
            .collect();
        fallback.sort_by_key(|(n, _)| *n);
        slide_paths = fallback.into_iter().map(|(_, p)| p).collect();
    }
    if slide_paths.is_empty() {
        return Err(CodecError::Pptx("no slides found in PPTX archive".to_string()));
    }

    let mut warnings = Vec::new();
    if slide_paths.len() > MAX_IMPORT_PAGES {
        warnings.push(format!(
            "truncated presentation from {} to {MAX_IMPORT_PAGES} slides",
            slide_paths.len()
        ));
        slide_paths.truncate(MAX_IMPORT_PAGES);
    }

    let mut pages = Vec::with_capacity(slide_paths.len());
    let mut media: BTreeMap<String, SlideMediaAsset> = BTreeMap::new();
    let mut media_by_path: HashMap<String, String> = HashMap::new();
    let mut media_count = 0usize;
    let mut total_shapes = 0usize;
    let mut skipped_media = 0usize;

    for (i, slide_path) in slide_paths.iter().enumerate() {
        let sld_xml = read_xml(slide_path)?
            .ok_or_else(|| CodecError::Pptx(format!("missing slide {slide_path}")))?;

        let mut notes_text = String::new();
        let mut slide_image_rels = HashMap::new();
        if let Some(slide_rels) = read_xml(&rels_path_for(slide_path))? {
            for rel in children(Some(&slide_rels), Some("Relationship")) {
                let rel_type = rel.attr("Type").unwrap_or("");
                let Some(target) = rel.attr("Target") else {
                    continue;
                };
                if rel_type.ends_with("/notesSlide") {
                    let notes_path = resolve_rel_target(slide_path, target);
                    if let Some(notes_xml) = read_xml(&notes_path)? {
                        let sp_tree = child(child(Some(&notes_xml), "p:cSld"), "p:spTree");
                        let mut parts = Vec::new();
                        for sp in children(sp_tree, Some("p:sp")) {
                            let ph_type = child(
                                child(child(Some(sp), "p:nvSpPr"), "p:nvPr"),
                                "p:ph",
                            )
                            .and_then(|e| e.attr("type"));
                            if matches!(ph_type, Some("sldNum" | "sldImg")) {
                                continue;
                            }
                            let txt = extract_tx_body(child(Some(sp), "p:txBody")).text;
                            let trimmed = txt.trim();
                            if !trimmed.is_empty() {
                                parts.push(trimmed.to_string());
                            }
                        }
                        notes_text = parts.join("\n");
                    }
                } else if rel_type.ends_with("/image") {
                    if let Some(rid) = rel.attr("Id") {
                        let media_path = resolve_rel_target(slide_path, target);
                        if let Some(entry) = by_name.get(&media_path) {
                            let media_id = if let Some(existing) = media_by_path.get(&media_path) {
                                existing.clone()
                            } else if let Ok(raw) = read_zip_entry(bytes, entry, 10 * 1024 * 1024) {
                                media_count += 1;
                                let id = format!("media-{media_count}");
                                media_by_path.insert(media_path.clone(), id.clone());
                                media.insert(
                                    id.clone(),
                                    SlideMediaAsset {
                                        id: id.clone(),
                                        mime_type: mime_for_media_path(&media_path).to_string(),
                                        data: raw,
                                        name: media_path.rsplit('/').next().map(ToString::to_string),
                                    },
                                );
                                id
                            } else {
                                continue;
                            };
                            slide_image_rels.insert(rid.to_string(), media_id);
                        }
                    }
                }
            }
        }

        let hidden = matches!(sld_xml.attr("show"), Some("0" | "false"));
        let c_sld = child(Some(&sld_xml), "p:cSld");
        let background =
            extract_solid_color(child(child(c_sld, "p:bg"), "p:bgPr")).unwrap_or_default();
        let sp_tree = child(c_sld, "p:spTree");

        let mut title = String::new();
        let mut body = String::new();
        let mut has_ctr_title = false;
        let mut has_title_ph = false;
        let mut has_body_ph = false;
        let mut shapes = Vec::new();
        let mut shape_seq = 0usize;
        let slide_num = i + 1;

        for node in children(sp_tree, None) {
            match node.name.as_str() {
                "p:pic" => {
                    let blip_fill = child(Some(node), "p:blipFill");
                    let embed_id = child(blip_fill, "a:blip").and_then(|e| e.attr("r:embed"));
                    let media_id = embed_id.and_then(|id| slide_image_rels.get(id)).cloned();
                    let rect =
                        parse_xfrm(child(child(Some(node), "p:spPr"), "a:xfrm"), slide_cx, slide_cy);
                    if let (Some(mid), Some((x, y, w, h, rot))) = (media_id, rect) {
                        if shapes.len() < MAX_IMPORT_SHAPES_PER_SLIDE {
                            let crop = child(blip_fill, "a:srcRect").and_then(|sr| {
                                let l = clamp(
                                    sr.attr("l").and_then(|v| v.parse::<f64>().ok()).unwrap_or(0.0)
                                        / 100_000.0,
                                    0.0,
                                    0.99,
                                );
                                let t = clamp(
                                    sr.attr("t").and_then(|v| v.parse::<f64>().ok()).unwrap_or(0.0)
                                        / 100_000.0,
                                    0.0,
                                    0.99,
                                );
                                let r = clamp(
                                    sr.attr("r").and_then(|v| v.parse::<f64>().ok()).unwrap_or(0.0)
                                        / 100_000.0,
                                    0.0,
                                    0.99,
                                );
                                let b = clamp(
                                    sr.attr("b").and_then(|v| v.parse::<f64>().ok()).unwrap_or(0.0)
                                        / 100_000.0,
                                    0.0,
                                    0.99,
                                );
                                let cw = round2((1.0 - l - r).max(0.01));
                                let ch = round2((1.0 - t - b).max(0.01));
                                ((l > 0.0 || t > 0.0 || r > 0.0 || b > 0.0)
                                    && l + cw <= 1.001
                                    && t + ch <= 1.001)
                                    .then_some(SlideImageCrop {
                                        x: round2(l),
                                        y: round2(t),
                                        w: cw,
                                        h: ch,
                                    })
                            });
                            shape_seq += 1;
                            shapes.push(SlideShape {
                                id: format!("imp-{slide_num}-img-{shape_seq}"),
                                kind: SlideShapeKind::Image,
                                x,
                                y,
                                width: Some(w),
                                height: Some(h),
                                rotation: Some(rot),
                                color: "#ffffff".to_string(),
                                media_id: Some(mid),
                                crop,
                                ..Default::default()
                            });
                        }
                    } else {
                        skipped_media += 1;
                    }
                }
                "p:graphicFrame" => {
                    let tbl = child(
                        child(child(Some(node), "a:graphic"), "a:graphicData"),
                        "a:tbl",
                    );
                    let rect = parse_xfrm(child(Some(node), "p:xfrm"), slide_cx, slide_cy);
                    if let (Some(tbl_el), Some((x, y, w, h, rot))) = (tbl, rect) {
                        if shapes.len() < MAX_IMPORT_SHAPES_PER_SLIDE {
                            let tbl_pr = child(Some(tbl_el), "a:tblPr");
                            let header_row =
                                matches!(tbl_pr.and_then(|e| e.attr("firstRow")), Some("1" | "true"));
                            let mut rows = Vec::new();
                            let mut header_fill = None;
                            for tr in children(Some(tbl_el), Some("a:tr")) {
                                let mut cells = Vec::new();
                                for tc in children(Some(tr), Some("a:tc")) {
                                    if rows.is_empty() && header_fill.is_none() {
                                        header_fill = extract_solid_color(child(Some(tc), "a:tcPr"));
                                    }
                                    cells.push(extract_tx_body(child(Some(tc), "a:txBody")).text);
                                }
                                rows.push(cells);
                            }
                            shape_seq += 1;
                            shapes.push(SlideShape {
                                id: format!("imp-{slide_num}-tbl-{shape_seq}"),
                                kind: SlideShapeKind::Table,
                                x,
                                y,
                                width: Some(w),
                                height: Some(h),
                                rotation: Some(rot),
                                color: header_fill.clone().unwrap_or_else(|| "#3370ff".to_string()),
                                table: Some(SlideTableData {
                                    rows,
                                    header_row,
                                    header_fill,
                                    border_color: None,
                                }),
                                ..Default::default()
                            });
                        }
                    } else {
                        skipped_media += 1;
                    }
                }
                "p:cxnSp" => {
                    if shapes.len() >= MAX_IMPORT_SHAPES_PER_SLIDE {
                        continue;
                    }
                    let sp_pr = child(Some(node), "p:spPr");
                    let Some((x, y, w, h, rot)) = parse_xfrm(child(sp_pr, "a:xfrm"), slide_cx, slide_cy)
                    else {
                        continue;
                    };
                    let ln = child(sp_pr, "a:ln");
                    let color = extract_solid_color(ln).unwrap_or_else(|| "#3370ff".to_string());
                    shape_seq += 1;
                    shapes.push(SlideShape {
                        id: format!("imp-{slide_num}-ln-{shape_seq}"),
                        kind: parse_connector_kind(ln),
                        x,
                        y,
                        width: Some(w),
                        height: Some(h),
                        rotation: Some(rot),
                        color,
                        ..Default::default()
                    });
                }
                "p:sp" => {
                    let nv_sp_pr = child(Some(node), "p:nvSpPr");
                    let c_nv_sp_pr = child(nv_sp_pr, "p:cNvSpPr");
                    let ph = child(child(nv_sp_pr, "p:nvPr"), "p:ph");
                    let extracted = extract_tx_body(child(Some(node), "p:txBody"));

                    if let Some(ph_el) = ph {
                        let ph_type = ph_el.attr("type");
                        if matches!(ph_type, Some("sldNum" | "dt" | "ftr" | "hdr")) {
                            continue;
                        }
                        if ph_type == Some("ctrTitle") {
                            has_ctr_title = true;
                            if !title.is_empty() && !extracted.text.is_empty() {
                                title.push(' ');
                            }
                            title.push_str(&extracted.text);
                            continue;
                        }
                        if ph_type == Some("title") {
                            has_title_ph = true;
                            if !title.is_empty() && !extracted.text.is_empty() {
                                title.push(' ');
                            }
                            title.push_str(&extracted.text);
                            continue;
                        }
                        has_body_ph = true;
                        if !extracted.text.is_empty() {
                            if !body.is_empty() {
                                body.push('\n');
                            }
                            body.push_str(&extracted.text);
                        }
                        continue;
                    }

                    if shapes.len() >= MAX_IMPORT_SHAPES_PER_SLIDE {
                        continue;
                    }
                    let sp_pr = child(Some(node), "p:spPr");
                    let Some((x, y, w, h, rot)) =
                        parse_xfrm(child(sp_pr, "a:xfrm"), slide_cx, slide_cy)
                    else {
                        continue;
                    };
                    let prst = child(sp_pr, "a:prstGeom").and_then(|e| e.attr("prst"));
                    let fill_color = extract_solid_color(sp_pr);
                    let line_color = extract_solid_color(child(sp_pr, "a:ln"));
                    let is_tx_box =
                        matches!(c_nv_sp_pr.and_then(|e| e.attr("txBox")), Some("1" | "true"));

                    shape_seq += 1;
                    if is_tx_box || (fill_color.is_none() && !extracted.text.trim().is_empty()) {
                        shapes.push(SlideShape {
                            id: format!("imp-{slide_num}-txt-{shape_seq}"),
                            kind: SlideShapeKind::Text,
                            x,
                            y,
                            width: Some(w),
                            height: Some(h),
                            rotation: Some(rot),
                            color: extracted.color.unwrap_or_else(|| "#1f2329".to_string()),
                            text: Some(extracted.text.chars().take(1000).collect()),
                            font_size: Some(extracted.font_size.unwrap_or(24.0)),
                            bold: Some(extracted.bold.unwrap_or(false)),
                            align: Some(extracted.align.unwrap_or(SlideTextAlign::Left)),
                            ..Default::default()
                        });
                    } else {
                        shapes.push(SlideShape {
                            id: format!("imp-{slide_num}-shp-{shape_seq}"),
                            kind: SlideShapeKind::from_prst(prst),
                            x,
                            y,
                            width: Some(w),
                            height: Some(h),
                            rotation: Some(rot),
                            color: fill_color
                                .or(line_color)
                                .unwrap_or_else(|| "#3370ff".to_string()),
                            ..Default::default()
                        });
                    }
                }
                _ => {}
            }
        }

        let layout = if has_ctr_title {
            SlideLayout::Title
        } else if has_title_ph && !has_body_ph && body.is_empty() {
            SlideLayout::BlankTitle
        } else if !has_title_ph && !has_body_ph && title.is_empty() && body.is_empty() {
            SlideLayout::Blank
        } else {
            SlideLayout::Default
        };

        total_shapes += shapes.len();
        pages.push(PptxSlide {
            title: title.trim().chars().take(200).collect(),
            body,
            background,
            layout,
            notes: notes_text.trim().to_string(),
            hidden,
            shapes,
        });
    }

    if skipped_media > 0 {
        warnings.push(format!("skipped {skipped_media} unsupported media/chart shapes"));
    }

    Ok(PptxImportResult {
        pages,
        shape_count: total_shapes,
        warnings,
        media,
    })
}

// ---------- Pure-Rust 16:9 SVG slide renderer ----------

const CHART_PALETTE: [&str; 6] = [
    "#3370ff", "#00b42a", "#ff7d00", "#f53f3f", "#722ed1", "#14c9c9",
];

fn encode_base64(bytes: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let b0 = chunk[0] as u32;
        let b1 = chunk.get(1).copied().unwrap_or(0) as u32;
        let b2 = chunk.get(2).copied().unwrap_or(0) as u32;
        let triple = (b0 << 16) | (b1 << 8) | b2;
        out.push(TABLE[((triple >> 18) & 0x3f) as usize] as char);
        out.push(TABLE[((triple >> 12) & 0x3f) as usize] as char);
        out.push(if chunk.len() > 1 {
            TABLE[((triple >> 6) & 0x3f) as usize] as char
        } else {
            '='
        });
        out.push(if chunk.len() > 2 {
            TABLE[(triple & 0x3f) as usize] as char
        } else {
            '='
        });
    }
    out
}

fn wrap_lines(text: &str, max_chars_per_line: f64) -> Vec<String> {
    let limit = max_chars_per_line.floor().max(4.0);
    let mut out = Vec::new();
    for raw_line in text.replace("\r\n", "\n").split('\n') {
        if raw_line.is_empty() {
            out.push(String::new());
            continue;
        }
        let mut current = String::new();
        let mut width = 0.0;
        for ch in raw_line.chars() {
            let cw = if (ch as u32) > 0x2e80 { 1.85 } else { 1.0 };
            if width + cw > limit && !current.is_empty() {
                out.push(std::mem::take(&mut current));
                current.push(ch);
                width = cw;
            } else {
                current.push(ch);
                width += cw;
            }
        }
        if !current.is_empty() {
            out.push(current);
        }
    }
    out
}

fn render_text_block_svg(
    text: &str,
    rect: (f64, f64, f64, f64),
    font_size: f64,
    color: &str,
    bold: bool,
    align: SlideTextAlign,
    font_family: &str,
) -> String {
    if text.is_empty() {
        return String::new();
    }
    let (x, y, w, h) = rect;
    let chars_per_line = (w / (font_size * 0.58)).max(6.0);
    let lines = wrap_lines(text, chars_per_line);
    let line_height = font_size * 1.35;
    let max_lines = (h / line_height).floor().max(1.0) as usize;
    let (anchor, text_x) = match align {
        SlideTextAlign::Center => ("middle", x + w / 2.0),
        SlideTextAlign::Right => ("end", x + w),
        SlideTextAlign::Left => ("start", x),
    };
    let weight = if bold { "700" } else { "400" };
    let tspans: String = lines
        .into_iter()
        .take(max_lines)
        .enumerate()
        .map(|(i, line)| {
            let body = if line.is_empty() { " " } else { &line };
            format!(
                r#"<tspan x="{text_x:.1}" y="{:.1}">{}</tspan>"#,
                y + font_size + i as f64 * line_height,
                escape_xml(body)
            )
        })
        .collect();
    format!(
        r#"<text font-family="{}" font-size="{font_size}" font-weight="{weight}" fill="{}" text-anchor="{anchor}">{tspans}</text>"#,
        escape_xml(font_family),
        escape_xml(color)
    )
}

fn regular_polygon_points(cx: f64, cy: f64, rx: f64, ry: f64, sides: usize, offset_deg: f64) -> String {
    (0..sides)
        .map(|i| {
            let rad = (offset_deg + (360.0 / sides as f64) * i as f64).to_radians();
            format!("{:.1},{:.1}", cx + rx * rad.cos(), cy + ry * rad.sin())
        })
        .collect::<Vec<_>>()
        .join(" ")
}

fn star5_points(cx: f64, cy: f64, rx: f64, ry: f64) -> String {
    (0..10)
        .map(|i| {
            let rf = if i % 2 == 0 { 1.0 } else { 0.42 };
            let rad = (-90.0 + 36.0 * i as f64).to_radians();
            format!(
                "{:.1},{:.1}",
                cx + rx * rf * rad.cos(),
                cy + ry * rf * rad.sin()
            )
        })
        .collect::<Vec<_>>()
        .join(" ")
}

fn render_table_svg(
    table: &SlideTableData,
    rect: (f64, f64, f64, f64),
    font_family: &str,
) -> String {
    let empty_row = vec![String::new()];
    let rows: &[Vec<String>] = if table.rows.is_empty() {
        std::slice::from_ref(&empty_row)
    } else {
        &table.rows
    };
    let cols = rows.iter().map(Vec::len).max().unwrap_or(1).max(1);
    let (rx, ry, rw, rh) = rect;
    let cw = rw / cols as f64;
    let cell_h = rh / rows.len() as f64;
    let header_fill = table.header_fill.as_deref().unwrap_or("#3370ff");
    let border = table.border_color.as_deref().unwrap_or("#d0d5dd");
    let mut parts = String::new();

    for (r, row) in rows.iter().enumerate() {
        let is_header = table.header_row && r == 0;
        for c in 0..cols {
            let cx = rx + c as f64 * cw;
            let cy = ry + r as f64 * cell_h;
            let fill = if is_header {
                header_fill
            } else if r % 2 == 1 {
                "#f5f7fb"
            } else {
                "#ffffff"
            };
            let txt_color = if is_header { "#ffffff" } else { "#1f2329" };
            let raw_val = row.get(c).map(String::as_str).unwrap_or("");
            let cell_font = ((cw - 12.0) / 7.2).floor().clamp(10.0, 13.0);
            let max_chars = ((cw - 16.0) / (cell_font * 0.6)).floor().max(4.0) as usize;
            let cell_val = if raw_val.chars().count() > max_chars {
                let mut s: String = raw_val.chars().take(max_chars - 1).collect();
                s.push('…');
                s
            } else {
                raw_val.to_string()
            };
            let _ = write!(
                parts,
                r#"<rect x="{cx:.1}" y="{cy:.1}" width="{cw:.1}" height="{cell_h:.1}" fill="{}" stroke="{}" stroke-width="1"/>"#,
                escape_xml(fill),
                escape_xml(border)
            );
            let _ = write!(
                parts,
                r#"<text x="{:.1}" y="{:.1}" font-family="{}" font-size="{cell_font}" font-weight="{}" fill="{txt_color}">{}</text>"#,
                cx + 8.0,
                cy + cell_h * 0.62,
                escape_xml(font_family),
                if is_header { "700" } else { "400" },
                escape_xml(&cell_val)
            );
        }
    }
    format!(r#"<g data-kind="table">{parts}</g>"#)
}

fn render_chart_svg(
    chart: &SlideChartData,
    rect: (f64, f64, f64, f64),
    font_family: &str,
) -> String {
    let (rx, ry, rw, rh) = rect;
    let mut parts = format!(
        r##"<rect x="{rx:.1}" y="{ry:.1}" width="{rw:.1}" height="{rh:.1}" rx="8" fill="#f8fafc" stroke="#e2e8f0" stroke-width="1"/>"##
    );
    let pad = 28.0;
    let title_h = if chart.title.as_ref().is_some_and(|t| !t.is_empty()) {
        24.0
    } else {
        8.0
    };
    if let Some(ref t) = chart.title {
        if !t.is_empty() {
            let _ = write!(
                parts,
                r##"<text x="{:.1}" y="{:.1}" font-family="{}" font-size="15" font-weight="700" fill="#1f2329" text-anchor="middle">{}</text>"##,
                rx + rw / 2.0,
                ry + 22.0,
                escape_xml(font_family),
                escape_xml(t)
            );
        }
    }
    let plot_x = rx + pad;
    let plot_y = ry + title_h + 8.0;
    let plot_w = (rw - pad * 2.0).max(20.0);
    let plot_h = (rh - title_h - pad - 14.0).max(20.0);
    let max_val = chart
        .series
        .iter()
        .flat_map(|s| s.values.iter())
        .map(|v| v.abs())
        .fold(1.0_f64, f64::max);

    match chart.chart_type {
        SlideChartType::Pie => {
            let vals = chart
                .series
                .first()
                .map(|s| s.values.as_slice())
                .unwrap_or(&[]);
            let total: f64 = vals.iter().map(|v| v.max(0.0)).sum::<f64>().max(1.0);
            let cx = plot_x + plot_w / 2.0;
            let cy = plot_y + plot_h / 2.0;
            let r = plot_w.min(plot_h) * 0.42;
            let mut angle = -std::f64::consts::FRAC_PI_2;
            for (i, &raw_v) in vals.iter().enumerate() {
                let slice = (raw_v.max(0.0) / total) * std::f64::consts::TAU;
                let x1 = cx + r * angle.cos();
                let y1 = cy + r * angle.sin();
                let x2 = cx + r * (angle + slice).cos();
                let y2 = cy + r * (angle + slice).sin();
                let large = usize::from(slice > std::f64::consts::PI);
                let color = CHART_PALETTE[i % CHART_PALETTE.len()];
                let _ = write!(
                    parts,
                    r#"<path d="M {cx:.1} {cy:.1} L {x1:.1} {y1:.1} A {r:.1} {r:.1} 0 {large} 1 {x2:.1} {y2:.1} Z" fill="{color}"/>"#
                );
                angle += slice;
            }
        }
        SlideChartType::Line => {
            let cats = chart.categories.len().max(1);
            for (s_idx, s) in chart.series.iter().enumerate() {
                let color = s
                    .color
                    .as_deref()
                    .unwrap_or(CHART_PALETTE[s_idx % CHART_PALETTE.len()]);
                let pts: Vec<String> = s
                    .values
                    .iter()
                    .enumerate()
                    .map(|(idx, &v)| {
                        let px = plot_x
                            + if cats == 1 {
                                plot_w / 2.0
                            } else {
                                (idx as f64 / (cats - 1) as f64) * plot_w
                            };
                        let py = plot_y + plot_h - (v.max(0.0) / max_val) * plot_h;
                        format!("{px:.1},{py:.1}")
                    })
                    .collect();
                let _ = write!(
                    parts,
                    r#"<polyline points="{}" fill="none" stroke="{}" stroke-width="2.5"/>"#,
                    pts.join(" "),
                    escape_xml(color)
                );
            }
        }
        SlideChartType::Bar => {
            let cats = chart.categories.len().max(1);
            let s_count = chart.series.len().max(1);
            let group_h = plot_h / cats as f64;
            let bar_h = ((group_h * 0.72) / s_count as f64).max(4.0);
            for c in 0..cats {
                for (s_idx, s) in chart.series.iter().enumerate() {
                    let val = s.values.get(c).copied().unwrap_or(0.0).max(0.0);
                    let bw = (val / max_val) * plot_w;
                    let by = plot_y + c as f64 * group_h + group_h * 0.14 + s_idx as f64 * bar_h;
                    let color = s
                        .color
                        .as_deref()
                        .unwrap_or(CHART_PALETTE[s_idx % CHART_PALETTE.len()]);
                    let _ = write!(
                        parts,
                        r#"<rect x="{plot_x:.1}" y="{by:.1}" width="{bw:.1}" height="{:.1}" fill="{}"/>"#,
                        bar_h - 1.0,
                        escape_xml(color)
                    );
                }
            }
        }
        SlideChartType::Column => {
            let cats = chart.categories.len().max(1);
            let s_count = chart.series.len().max(1);
            let group_w = plot_w / cats as f64;
            let bar_w = ((group_w * 0.72) / s_count as f64).max(4.0);
            for c in 0..cats {
                for (s_idx, s) in chart.series.iter().enumerate() {
                    let val = s.values.get(c).copied().unwrap_or(0.0).max(0.0);
                    let bh = (val / max_val) * plot_h;
                    let bx = plot_x + c as f64 * group_w + group_w * 0.14 + s_idx as f64 * bar_w;
                    let by = plot_y + plot_h - bh;
                    let color = s
                        .color
                        .as_deref()
                        .unwrap_or(CHART_PALETTE[s_idx % CHART_PALETTE.len()]);
                    let _ = write!(
                        parts,
                        r#"<rect x="{bx:.1}" y="{by:.1}" width="{:.1}" height="{bh:.1}" fill="{}"/>"#,
                        bar_w - 1.0,
                        escape_xml(color)
                    );
                }
            }
        }
    }
    format!(r#"<g data-kind="chart">{parts}</g>"#)
}

fn render_shape_svg(
    shape: &SlideShape,
    slide_w: f64,
    slide_h: f64,
    font_family: &str,
    media: &BTreeMap<String, SlideMediaAsset>,
) -> String {
    let x = (shape.x / 100.0) * slide_w;
    let y = (shape.y / 100.0) * slide_h;
    let w = (shape.width.unwrap_or(16.0) / 100.0) * slide_w;
    let h = (shape.height.unwrap_or(20.0) / 100.0) * slide_h;
    let cx = x + w / 2.0;
    let cy = y + h / 2.0;
    let color = if shape.color.is_empty() {
        "#3370ff"
    } else {
        shape.color.as_str()
    };
    let rot = match shape.rotation {
        Some(r) if r != 0.0 => format!(r#" transform="rotate({r} {cx:.1} {cy:.1})""#),
        _ => String::new(),
    };
    let opacity = match shape.opacity {
        Some(o) => format!(r#" opacity="{o}""#),
        None => String::new(),
    };

    let inner = match shape.kind {
        SlideShapeKind::Rectangle => format!(
            r#"<rect x="{x:.1}" y="{y:.1}" width="{w:.1}" height="{h:.1}" fill="{}"/>"#,
            escape_xml(color)
        ),
        SlideShapeKind::RoundedRectangle => format!(
            r#"<rect x="{x:.1}" y="{y:.1}" width="{w:.1}" height="{h:.1}" rx="{:.1}" fill="{}"/>"#,
            w.min(h) * 0.15,
            escape_xml(color)
        ),
        SlideShapeKind::Ellipse => format!(
            r#"<ellipse cx="{cx:.1}" cy="{cy:.1}" rx="{:.1}" ry="{:.1}" fill="{}"/>"#,
            w / 2.0,
            h / 2.0,
            escape_xml(color)
        ),
        SlideShapeKind::Triangle => format!(
            r#"<polygon points="{cx:.1},{y:.1} {:.1},{:.1} {x:.1},{:.1}" fill="{}"/>"#,
            x + w,
            y + h,
            y + h,
            escape_xml(color)
        ),
        SlideShapeKind::RightTriangle => format!(
            r#"<polygon points="{x:.1},{y:.1} {:.1},{:.1} {x:.1},{:.1}" fill="{}"/>"#,
            x + w,
            y + h,
            y + h,
            escape_xml(color)
        ),
        SlideShapeKind::Diamond => format!(
            r#"<polygon points="{cx:.1},{y:.1} {:.1},{cy:.1} {cx:.1},{:.1} {x:.1},{cy:.1}" fill="{}"/>"#,
            x + w,
            y + h,
            escape_xml(color)
        ),
        SlideShapeKind::Pentagon => format!(
            r#"<polygon points="{}" fill="{}"/>"#,
            regular_polygon_points(cx, cy, w / 2.0, h / 2.0, 5, -90.0),
            escape_xml(color)
        ),
        SlideShapeKind::Hexagon => format!(
            r#"<polygon points="{}" fill="{}"/>"#,
            regular_polygon_points(cx, cy, w / 2.0, h / 2.0, 6, 0.0),
            escape_xml(color)
        ),
        SlideShapeKind::Star => format!(
            r#"<polygon points="{}" fill="{}"/>"#,
            star5_points(cx, cy, w / 2.0, h / 2.0),
            escape_xml(color)
        ),
        SlideShapeKind::Parallelogram => format!(
            r#"<polygon points="{:.1},{y:.1} {:.1},{y:.1} {:.1},{:.1} {x:.1},{:.1}" fill="{}"/>"#,
            x + w * 0.2,
            x + w,
            x + w * 0.8,
            y + h,
            y + h,
            escape_xml(color)
        ),
        SlideShapeKind::Trapezoid => format!(
            r#"<polygon points="{:.1},{y:.1} {:.1},{y:.1} {:.1},{:.1} {x:.1},{:.1}" fill="{}"/>"#,
            x + w * 0.18,
            x + w * 0.82,
            x + w,
            y + h,
            y + h,
            escape_xml(color)
        ),
        SlideShapeKind::ArrowRight => format!(
            r#"<polygon points="{x:.1},{:.1} {:.1},{:.1} {:.1},{y:.1} {:.1},{cy:.1} {:.1},{:.1} {:.1},{:.1} {x:.1},{:.1}" fill="{}"/>"#,
            y + h * 0.25,
            x + w * 0.62,
            y + h * 0.25,
            x + w * 0.62,
            x + w,
            x + w * 0.62,
            y + h,
            x + w * 0.62,
            y + h * 0.75,
            y + h * 0.75,
            escape_xml(color)
        ),
        SlideShapeKind::Line
        | SlideShapeKind::LineArrow
        | SlideShapeKind::LineArrowFilled
        | SlideShapeKind::LineDot
        | SlideShapeKind::LineDoubleArrow => {
            let marker_end = match shape.kind {
                SlideShapeKind::LineDot => r#" marker-end="url(#jg-dot)""#,
                SlideShapeKind::Line => "",
                _ => r#" marker-end="url(#jg-arrow)""#,
            };
            let marker_start = if shape.kind == SlideShapeKind::LineDoubleArrow {
                r#" marker-start="url(#jg-arrow-start)""#
            } else {
                ""
            };
            format!(
                r#"<line x1="{x:.1}" y1="{cy:.1}" x2="{:.1}" y2="{cy:.1}" stroke="{}" stroke-width="{}"{marker_start}{marker_end}/>"#,
                x + w,
                escape_xml(color),
                shape.stroke_width.unwrap_or(3.0)
            )
        }
        SlideShapeKind::Text => {
            let content = match &shape.paragraphs {
                Some(ps) => ps
                    .iter()
                    .map(|p| {
                        let prefix = if p.bullet { "• " } else { "" };
                        let txt: String = p.runs.iter().map(|r| r.text.as_str()).collect();
                        format!("{prefix}{txt}")
                    })
                    .collect::<Vec<_>>()
                    .join("\n"),
                None => shape.text.clone().unwrap_or_default(),
            };
            render_text_block_svg(
                &content,
                (x, y, w, h),
                shape.font_size.unwrap_or(24.0),
                color,
                shape.bold.unwrap_or(false),
                shape.align.unwrap_or(SlideTextAlign::Left),
                font_family,
            )
        }
        SlideShapeKind::Table => shape
            .table
            .as_ref()
            .map(|t| render_table_svg(t, (x, y, w, h), font_family))
            .unwrap_or_default(),
        SlideShapeKind::Chart => shape
            .chart
            .as_ref()
            .map(|c| render_chart_svg(c, (x, y, w, h), font_family))
            .unwrap_or_default(),
        SlideShapeKind::Image => {
            if let Some(asset) = shape.media_id.as_deref().and_then(|id| media.get(id)) {
                let href = format!("data:{};base64,{}", asset.mime_type, encode_base64(&asset.data));
                format!(
                    r#"<image x="{x:.1}" y="{y:.1}" width="{w:.1}" height="{h:.1}" href="{href}" preserveAspectRatio="xMidYMid meet"/>"#
                )
            } else {
                format!(
                    r##"<rect x="{x:.1}" y="{y:.1}" width="{w:.1}" height="{h:.1}" fill="#e2e8f0" stroke="#94a3b8" stroke-dasharray="6 4"/>"##
                )
            }
        }
        SlideShapeKind::Video => {
            let play_r = (w.min(h) * 0.14).max(12.0);
            let label: String = shape
                .media_url
                .as_deref()
                .unwrap_or("Video")
                .chars()
                .take(48)
                .collect();
            format!(
                r##"<g data-kind="video"><rect x="{x:.1}" y="{y:.1}" width="{w:.1}" height="{h:.1}" rx="8" fill="#181a1f" stroke="{}" stroke-width="1.5"/><circle cx="{cx:.1}" cy="{cy:.1}" r="{play_r:.1}" fill="rgba(51,112,255,0.9)"/><polygon points="{:.1},{:.1} {:.1},{cy:.1} {:.1},{:.1}" fill="#ffffff"/><text x="{cx:.1}" y="{:.1}" font-family="{}" font-size="13" fill="#cbd5e1" text-anchor="middle">{}</text></g>"##,
                escape_xml(color),
                cx - play_r * 0.35,
                cy - play_r * 0.55,
                cx + play_r * 0.65,
                cx - play_r * 0.35,
                cy + play_r * 0.55,
                y + h - 14.0,
                escape_xml(font_family),
                escape_xml(&label)
            )
        }
        SlideShapeKind::Audio => {
            let badge_r = (h * 0.32).clamp(12.0, 22.0);
            let badge_cx = x + badge_r + 14.0;
            let bar_start = badge_cx + badge_r + 14.0;
            let bar_end = (x + w - 18.0).max(bar_start + 20.0);
            let label: String = shape
                .media_url
                .as_deref()
                .unwrap_or("Audio")
                .chars()
                .take(42)
                .collect();
            format!(
                r##"<g data-kind="audio"><rect x="{x:.1}" y="{y:.1}" width="{w:.1}" height="{h:.1}" rx="10" fill="#f0f5ff" stroke="{}" stroke-width="1.5"/><circle cx="{badge_cx:.1}" cy="{cy:.1}" r="{badge_r:.1}" fill="{}"/><polygon points="{:.1},{:.1} {:.1},{cy:.1} {:.1},{:.1}" fill="#ffffff"/><line x1="{bar_start:.1}" y1="{:.1}" x2="{bar_end:.1}" y2="{:.1}" stroke="#c8d4f4" stroke-width="4" stroke-linecap="round"/><text x="{bar_start:.1}" y="{:.1}" font-family="{}" font-size="13" font-weight="600" fill="#1f2329">{}</text></g>"##,
                escape_xml(color),
                escape_xml(color),
                badge_cx - badge_r * 0.28,
                cy - badge_r * 0.42,
                badge_cx + badge_r * 0.48,
                badge_cx - badge_r * 0.28,
                cy + badge_r * 0.42,
                cy + 8.0,
                cy + 8.0,
                cy - 2.0,
                escape_xml(font_family),
                escape_xml(&label)
            )
        }
    };
    format!(
        r#"<g data-shape-id="{}"{rot}{opacity}>{inner}</g>"#,
        escape_xml(&shape.id)
    )
}

/// Render one [`PptxSlide`] to a standalone deterministic 16:9 SVG document string.
pub fn render_slide_svg(page: &PptxSlide, options: &SlideSvgOptions) -> String {
    let width = options.width as f64;
    let height = options.height as f64;
    let theme = &options.theme;
    let bg = if page.background.is_empty() {
        theme.background.as_str()
    } else {
        page.background.as_str()
    };
    let dark = is_dark_color(bg);
    let title_color = if dark {
        theme.text_light.as_str()
    } else {
        theme.text_dark.as_str()
    };
    let body_color = if dark { "#e5e7eb" } else { "#374151" };

    let mut nodes = format!(
        r#"<rect x="0" y="0" width="{}" height="{}" fill="{}"/>"#,
        options.width,
        options.height,
        escape_xml(bg)
    );

    if page.layout == SlideLayout::Title {
        nodes.push_str(&render_text_block_svg(
            &page.title,
            (width * 0.08, height * 0.28, width * 0.84, height * 0.22),
            48.0,
            title_color,
            true,
            SlideTextAlign::Center,
            &theme.font_family,
        ));
        if !page.body.is_empty() {
            nodes.push_str(&render_text_block_svg(
                &page.body,
                (width * 0.12, height * 0.54, width * 0.76, height * 0.24),
                24.0,
                body_color,
                false,
                SlideTextAlign::Center,
                &theme.font_family,
            ));
        }
    } else if page.layout != SlideLayout::Blank {
        if !page.title.is_empty() {
            nodes.push_str(&render_text_block_svg(
                &page.title,
                (width * 0.06, height * 0.07, width * 0.88, height * 0.14),
                36.0,
                title_color,
                true,
                SlideTextAlign::Left,
                &theme.font_family,
            ));
        }
        if !page.body.is_empty() {
            nodes.push_str(&render_text_block_svg(
                &page.body,
                (width * 0.06, height * 0.24, width * 0.88, height * 0.66),
                22.0,
                body_color,
                false,
                SlideTextAlign::Left,
                &theme.font_family,
            ));
        }
    }

    for shape in &page.shapes {
        nodes.push_str(&render_shape_svg(
            shape,
            width,
            height,
            &theme.font_family,
            &options.media,
        ));
    }

    let defs = concat!(
        r#"<defs>"#,
        r#"<marker id="jg-arrow" viewBox="0 0 10 10" refX="8" refY="5" markerWidth="6" markerHeight="6" orient="auto"><path d="M 0 0 L 10 5 L 0 10 z" fill="context-stroke"/></marker>"#,
        r#"<marker id="jg-arrow-start" viewBox="0 0 10 10" refX="2" refY="5" markerWidth="6" markerHeight="6" orient="auto"><path d="M 10 0 L 0 5 L 10 10 z" fill="context-stroke"/></marker>"#,
        r#"<marker id="jg-dot" viewBox="0 0 10 10" refX="5" refY="5" markerWidth="6" markerHeight="6"><circle cx="5" cy="5" r="4" fill="context-stroke"/></marker>"#,
        r#"</defs>"#,
    );

    format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 {} {}" width="{}" height="{}">{defs}{nodes}</svg>"#,
        options.width, options.height, options.width, options.height
    )
}

/// Render every slide in a deck into SVG strings.
pub fn render_deck_svg(pages: &[PptxSlide], options: &SlideSvgOptions) -> Vec<String> {
    pages
        .iter()
        .map(|p| render_slide_svg(p, options))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pptx_roundtrip_slides_shapes_notes_and_svg() {
        let slides = vec![
            PptxSlide {
                title: "OpenLark Q4 Review".to_string(),
                body: "Annual Platform Update".to_string(),
                background: "#1f2329".to_string(),
                layout: SlideLayout::Title,
                notes: "Open with key metrics.".to_string(),
                hidden: false,
                shapes: vec![],
            },
            PptxSlide {
                title: "Architecture".to_string(),
                body: "Pure Rust Core".to_string(),
                background: "#ffffff".to_string(),
                layout: SlideLayout::Default,
                notes: "Explain WASM target.".to_string(),
                hidden: true,
                shapes: vec![
                    SlideShape {
                        id: "txt-1".to_string(),
                        kind: SlideShapeKind::Text,
                        x: 10.0,
                        y: 45.0,
                        width: Some(30.0),
                        height: Some(15.0),
                        color: "#3370ff".to_string(),
                        text: Some("Zero-DOM".to_string()),
                        font_size: Some(24.0),
                        bold: Some(true),
                        align: Some(SlideTextAlign::Center),
                        ..Default::default()
                    },
                    SlideShape {
                        id: "shp-1".to_string(),
                        kind: SlideShapeKind::Diamond,
                        x: 50.0,
                        y: 40.0,
                        width: Some(15.0),
                        height: Some(25.0),
                        color: "#00b42a".to_string(),
                        ..Default::default()
                    },
                    SlideShape {
                        id: "ln-1".to_string(),
                        kind: SlideShapeKind::LineArrow,
                        x: 40.0,
                        y: 50.0,
                        width: Some(10.0),
                        height: Some(5.0),
                        color: "#1f2329".to_string(),
                        ..Default::default()
                    },
                ],
            },
        ];

        let bytes = export_slides_to_pptx(&slides).unwrap();
        let imported = parse_pptx_to_slides(&bytes).unwrap();
        assert_eq!(imported.pages.len(), 2);
        assert_eq!(imported.pages[0].title, "OpenLark Q4 Review");
        assert_eq!(imported.pages[0].layout, SlideLayout::Title);
        assert_eq!(imported.pages[0].notes, "Open with key metrics.");
        assert!(imported.pages[1].hidden);
        assert_eq!(imported.pages[1].shapes.len(), 3);
        assert_eq!(imported.pages[1].shapes[0].kind, SlideShapeKind::Text);
        assert_eq!(imported.pages[1].shapes[1].kind, SlideShapeKind::Diamond);
        assert_eq!(imported.pages[1].shapes[2].kind, SlideShapeKind::LineArrow);

        let svg = render_slide_svg(&imported.pages[1], &SlideSvgOptions::default());
        assert!(svg.contains(r#"viewBox="0 0 1280 720""#));
        assert!(svg.contains("Architecture"));
        assert!(svg.contains("Zero-DOM"));
        assert!(svg.contains("<polygon"));
    }
}
