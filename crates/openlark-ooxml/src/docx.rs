//! Bidirectional WordprocessingML (`.docx`) codec for OpenLark documents.
//!
//! Exports a valid `.docx` ZIP package from [`MdBlock`]s and imports `.docx`
//! packages back into [`MdBlock`]s, preserving headings (`h1`..`h9`), paragraphs,
//! lists (`bullet`, `ordered`, `todo`), callouts, quotes, code/math/diagram blocks,
//! dividers, tables (including `gridSpan`, `vMerge`, header row, alignment, shading),
//! inline marks (`bold`, `italic`, `underline`, `strike`, `code`, `link`, `color`, `bg`),
//! embedded images (PNG/JPEG/GIF), comments, footnotes/endnotes, and headers/footers.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::fmt::Write as _;

use serde::{Deserialize, Serialize};

use crate::markdown::{markdown_table_rows, MdBlock, MdSpan};
use crate::xml::{
    canonicalize_namespaces, child, children, escape_xml, parse_xml_with_options, text_content,
    XmlElement, XmlNode, XmlParseOptions,
};
use crate::zip::{
    create_zip_with_options, list_zip, read_zip_entry, CompressionMode, ZipCreateOptions, ZipEntry,
    ZipEntryInput,
};
use crate::{CodecError, Result};

pub const DOCX_MAX_BYTES: usize = 10 * 1024 * 1024;
const PART_LIMIT: usize = 64 * 1024 * 1024;
pub const DOCX_MIME: &str =
    "application/vnd.openxmlformats-officedocument.wordprocessingml.document";

const NS_W: &str = "http://schemas.openxmlformats.org/wordprocessingml/2006/main";
const NS_R: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
const NS_WP: &str = "http://schemas.openxmlformats.org/drawingml/2006/wordprocessingDrawing";
const NS_A: &str = "http://schemas.openxmlformats.org/drawingml/2006/main";
const NS_PIC: &str = "http://schemas.openxmlformats.org/drawingml/2006/picture";
const NS_MC: &str = "http://schemas.openxmlformats.org/markup-compatibility/2006";
const NS_PKG_REL: &str = "http://schemas.openxmlformats.org/package/2006/relationships";
const NS_XML: &str = "http://www.w3.org/XML/1998/namespace";

const REL_DOC: &str =
    "http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument";
const REL_BASE: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";

const TODO_UNCHECKED: char = '☐';
const TODO_CHECKED: char = '☑';
const MONO_FONT: &str = "Consolas";
const LIST_INDENT: i32 = 420;
const DOCX_BODY_WIDTH_EMU: i64 = (11906 - 1440 * 2) * 635;
const EMUS_PER_PX: i64 = 9525;

const CALLOUT_COLORS: [(&str, &str); 7] = [
    ("#FEF1E1", "#F9D7AF"),
    ("#E1EAFF", "#BACEFD"),
    ("#D9F5D6", "#B7EDB1"),
    ("#F5F6F7", "#DEE0E3"),
    ("#FFF4C9", "#F8E6AB"),
    ("#F8DEF8", "#EFB9EF"),
    ("#FDE2E2", "#F8C4C2"),
];

/// Embedded image payload inside a `.docx` archive.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DocxImage {
    pub data: Vec<u8>,
    pub content_type: &'static str,
    pub width: u32,
    pub height: u32,
}

/// Comment attached to a document block or exported at document end.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DocxExportComment {
    #[serde(default)]
    pub author: String,
    #[serde(default)]
    pub date: Option<String>,
    pub body: String,
    #[serde(default)]
    pub block_index: Option<usize>,
    #[serde(default)]
    pub resolved: bool,
}

/// Options for [`build_docx_with_options`].
#[derive(Debug, Clone, Default)]
pub struct DocxExportOptions {
    pub title: Option<String>,
    pub images: BTreeMap<String, DocxImage>,
    pub origin: Option<String>,
    pub timestamp: Option<String>,
    pub comments: Vec<DocxExportComment>,
    pub header_text: Option<String>,
    pub footer_text: Option<String>,
    pub include_page_numbers: bool,
    pub compression: CompressionMode,
}

/// Imported Word comment.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DocxImportedComment {
    pub id: String,
    pub author: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub date: Option<String>,
    pub text: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub quote: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub block_index: Option<usize>,
}

/// Imported Word footnote or endnote.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DocxImportedFootnote {
    pub id: String,
    pub kind: String,
    pub text: String,
}

/// Options for [`parse_docx_with_options`].
#[derive(Debug, Clone, Copy, Default)]
pub struct DocxImportOptions {
    pub load_images: bool,
}

/// Result of parsing a `.docx` file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DocxImportResult {
    pub blocks: Vec<MdBlock>,
    pub title: Option<String>,
    pub warnings: Vec<String>,
    pub images: BTreeMap<String, DocxImage>,
    pub comments: Vec<DocxImportedComment>,
    pub footnotes: Vec<DocxImportedFootnote>,
    pub header_text: Option<String>,
    pub footer_text: Option<String>,
}

/// Inspect PNG/JPEG/GIF header bytes for content type and pixel dimensions.
pub fn inspect_image_info(data: &[u8]) -> Option<(&'static str, u32, u32)> {
    if data.len() >= 24
        && data[0..8] == [0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a]
        && &data[12..16] == b"IHDR"
    {
        let w = u32::from_be_bytes([data[16], data[17], data[18], data[19]]);
        let h = u32::from_be_bytes([data[20], data[21], data[22], data[23]]);
        return Some(("image/png", w, h));
    }
    if data.len() >= 10 && (&data[0..3] == b"GIF") {
        let w = u16::from_le_bytes([data[6], data[7]]) as u32;
        let h = u16::from_le_bytes([data[8], data[9]]) as u32;
        return Some(("image/gif", w, h));
    }
    if data.len() >= 4 && data[0] == 0xff && data[1] == 0xd8 {
        let mut p = 2;
        while p + 9 < data.len() {
            if data[p] != 0xff {
                p += 1;
                continue;
            }
            let marker = data[p + 1];
            if marker == 0xd8 || marker == 0x01 || (0xd0..=0xd7).contains(&marker) || marker == 0xff {
                p += if marker == 0xff { 1 } else { 2 };
                continue;
            }
            let len = u16::from_be_bytes([data[p + 2], data[p + 3]]) as usize;
            if (0xc0..=0xcf).contains(&marker) && !matches!(marker, 0xc4 | 0xc8 | 0xcc) {
                let h = u16::from_be_bytes([data[p + 5], data[p + 6]]) as u32;
                let w = u16::from_be_bytes([data[p + 7], data[p + 8]]) as u32;
                return Some(("image/jpeg", w, h));
            }
            if len < 2 {
                break;
            }
            p += 2 + len;
        }
    }
    None
}

pub fn safe_docx_link(url: Option<&str>) -> Option<&str> {
    let u = url?;
    let lower = u.to_ascii_lowercase();
    if lower.starts_with("http://") || lower.starts_with("https://") || lower.starts_with("mailto:") {
        Some(u)
    } else {
        None
    }
}

fn absolute_link(url: Option<&str>, origin: Option<&str>) -> Option<String> {
    let u = url?;
    if u.starts_with("#/") {
        if let Some(orig) = origin {
            return Some(format!("{}/{u}", orig.trim_end_matches('/')));
        }
    }
    safe_docx_link(Some(u)).map(ToString::to_string)
}

fn hex_color(value: Option<&str>) -> Option<String> {
    let raw = value?.trim();
    let hex = raw.strip_prefix('#').unwrap_or(raw);
    if !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    if hex.len() == 6 {
        Some(hex.to_ascii_uppercase())
    } else if hex.len() == 3 {
        let mut out = String::with_capacity(6);
        for c in hex.chars() {
            let up = c.to_ascii_uppercase();
            out.push(up);
            out.push(up);
        }
        Some(out)
    } else {
        None
    }
}

fn text_content_xml(text: &str) -> String {
    let mut out = String::new();
    let mut buf = String::new();
    let flush = |buf: &mut String, out: &mut String| {
        if !buf.is_empty() {
            let _ = write!(
                out,
                r#"<w:t xml:space="preserve">{}</w:t>"#,
                escape_xml(buf)
            );
            buf.clear();
        }
    };
    for ch in text.chars() {
        match ch {
            '\n' => {
                flush(&mut buf, &mut out);
                out.push_str("<w:br/>");
            }
            '\t' => {
                flush(&mut buf, &mut out);
                out.push_str("<w:tab/>");
            }
            _ => buf.push(ch),
        }
    }
    flush(&mut buf, &mut out);
    out
}

struct RelItem {
    id: String,
    rel_type: String,
    target: String,
    external: bool,
}

struct MediaItem {
    name: String,
    data: Vec<u8>,
    ext: &'static str,
}

struct AssignedComment {
    cid: usize,
    comment: DocxExportComment,
    placed: bool,
}

struct DocxWriter<'a> {
    options: &'a DocxExportOptions,
    rels: Vec<RelItem>,
    media: Vec<MediaItem>,
    nums: Vec<usize>,
    comments: Vec<AssignedComment>,
    comments_by_block: HashMap<usize, Vec<usize>>,
    header_rel_id: Option<String>,
    footer_rel_id: Option<String>,
    doc_pr_id: usize,
    next_rel: usize,
}

impl<'a> DocxWriter<'a> {
    fn new(options: &'a DocxExportOptions) -> Self {
        let mut w = Self {
            options,
            rels: Vec::new(),
            media: Vec::new(),
            nums: Vec::new(),
            comments: Vec::new(),
            comments_by_block: HashMap::new(),
            header_rel_id: None,
            footer_rel_id: None,
            doc_pr_id: 1,
            next_rel: 1,
        };
        w.rel(&format!("{REL_BASE}/styles"), "styles.xml", false);
        w.rel(&format!("{REL_BASE}/numbering"), "numbering.xml", false);
        w.rel(&format!("{REL_BASE}/settings"), "settings.xml", false);

        for c in &options.comments {
            if c.body.trim().is_empty() {
                continue;
            }
            let idx = w.comments.len();
            if let Some(bi) = c.block_index {
                w.comments_by_block.entry(bi).or_default().push(idx);
            }
            w.comments.push(AssignedComment {
                cid: idx,
                comment: c.clone(),
                placed: false,
            });
        }
        if !w.comments.is_empty() {
            w.rel(&format!("{REL_BASE}/comments"), "comments.xml", false);
        }
        if options
            .header_text
            .as_deref()
            .is_some_and(|s| !s.trim().is_empty())
        {
            w.header_rel_id = Some(w.rel(&format!("{REL_BASE}/header"), "header1.xml", false));
        }
        if options
            .footer_text
            .as_deref()
            .is_some_and(|s| !s.trim().is_empty())
            || options.include_page_numbers
        {
            w.footer_rel_id = Some(w.rel(&format!("{REL_BASE}/footer"), "footer1.xml", false));
        }
        w
    }

    fn rel(&mut self, rel_type: &str, target: &str, external: bool) -> String {
        let id = format!("rId{}", self.next_rel);
        self.next_rel += 1;
        self.rels.push(RelItem {
            id: id.clone(),
            rel_type: rel_type.to_string(),
            target: target.to_string(),
            external,
        });
        id
    }

    fn take_block_comments(&mut self, block_idx: usize) -> Vec<usize> {
        let Some(indices) = self.comments_by_block.get(&block_idx) else {
            return Vec::new();
        };
        let mut out = Vec::new();
        for &idx in indices {
            if !self.comments[idx].placed {
                self.comments[idx].placed = true;
                out.push(self.comments[idx].cid);
            }
        }
        out
    }

    fn take_unplaced_comments(&mut self) -> Vec<usize> {
        let mut out = Vec::new();
        for c in &mut self.comments {
            if !c.placed {
                c.placed = true;
                out.push(c.cid);
            }
        }
        out
    }

    fn runs(&mut self, spans: &[MdSpan], extra_rpr: &str) -> String {
        let mut out = String::new();
        let mut i = 0;
        while i < spans.len() {
            let link = absolute_link(spans[i].link(), self.options.origin.as_deref());
            if let Some(ref href) = link {
                let mut inner = String::new();
                while i < spans.len()
                    && absolute_link(spans[i].link(), self.options.origin.as_deref()).as_deref()
                        == Some(href.as_str())
                {
                    inner.push_str(&self.run(&spans[i].text, &spans[i].marks, extra_rpr, true));
                    i += 1;
                }
                let rid = self.rel(&format!("{REL_BASE}/hyperlink"), href, true);
                let _ = write!(out, r#"<w:hyperlink r:id="{rid}" w:history="1">{inner}</w:hyperlink>"#);
            } else {
                out.push_str(&self.run(&spans[i].text, &spans[i].marks, extra_rpr, false));
                i += 1;
            }
        }
        out
    }

    fn run(
        &self,
        text: &str,
        marks: &BTreeMap<String, String>,
        extra_rpr: &str,
        is_link: bool,
    ) -> String {
        let mut rpr = String::new();
        if marks.contains_key("code") {
            rpr.push_str(r#"<w:rStyle w:val="OpenLarkInlineCode"/>"#);
            let _ = write!(
                rpr,
                r#"<w:rFonts w:ascii="{MONO_FONT}" w:hAnsi="{MONO_FONT}" w:cs="{MONO_FONT}"/>"#
            );
        } else if is_link {
            rpr.push_str(r#"<w:rStyle w:val="Hyperlink"/>"#);
        }
        if marks.contains_key("bold") {
            rpr.push_str("<w:b/><w:bCs/>");
        }
        if marks.contains_key("italic") {
            rpr.push_str("<w:i/><w:iCs/>");
        }
        if marks.contains_key("strike") {
            rpr.push_str("<w:strike/>");
        }
        if let Some(c) = hex_color(marks.get("color").map(String::as_str)) {
            let _ = write!(rpr, r#"<w:color w:val="{c}"/>"#);
        }
        if marks.contains_key("underline") {
            rpr.push_str(r#"<w:u w:val="single"/>"#);
        }
        if let Some(bg) = hex_color(marks.get("bg").map(String::as_str)) {
            let _ = write!(rpr, r#"<w:shd w:val="clear" w:color="auto" w:fill="{bg}"/>"#);
        }
        rpr.push_str(extra_rpr);
        let rpr_xml = if rpr.is_empty() {
            String::new()
        } else {
            format!("<w:rPr>{rpr}</w:rPr>")
        };
        format!("<w:r>{rpr_xml}{}</w:r>", text_content_xml(text))
    }

    fn image(&mut self, img: &DocxImage, name: &str, width_pct: Option<f64>) -> String {
        let ext = match img.content_type {
            "image/png" => "png",
            "image/gif" => "gif",
            _ => "jpeg",
        };
        let file = format!("image{}.{ext}", self.media.len() + 1);
        self.media.push(MediaItem {
            name: file.clone(),
            data: img.data.clone(),
            ext,
        });
        let rid = self.rel(&format!("{REL_BASE}/image"), &format!("media/{file}"), false);
        let natural = img.width.max(1) as i64;
        let cx = match width_pct {
            None => (natural * EMUS_PER_PX).min(DOCX_BODY_WIDTH_EMU).max(1),
            Some(pct) => ((DOCX_BODY_WIDTH_EMU as f64 * pct / 100.0).round() as i64).max(1),
        };
        let cy = (cx * img.height.max(1) as i64 / natural).max(1);
        let id = self.doc_pr_id;
        self.doc_pr_id += 1;
        format!(
            r#"<w:r><w:drawing><wp:inline distT="0" distB="0" distL="0" distR="0"><wp:extent cx="{cx}" cy="{cy}"/><wp:docPr id="{id}" name="图片 {id}" descr="{}"/><wp:cNvGraphicFramePr><a:graphicFrameLocks noChangeAspect="1"/></wp:cNvGraphicFramePr><a:graphic><a:graphicData uri="{NS_PIC}"><pic:pic><pic:nvPicPr><pic:cNvPr id="{id}" name="{file}"/><pic:cNvPicPr/></pic:nvPicPr><pic:blipFill><a:blip r:embed="{rid}"/><a:stretch><a:fillRect/></a:stretch></pic:blipFill><pic:spPr><a:xfrm><a:off x="0" y="0"/><a:ext cx="{cx}" cy="{cy}"/></a:xfrm><a:prstGeom prst="rect"><a:avLst/></a:prstGeom></pic:spPr></pic:pic></a:graphicData></a:graphic></wp:inline></w:drawing></w:r>"#,
            escape_xml(name)
        )
    }
}

fn paragraph_xml(ppr: &str, content: &str, comment_ids: &[usize]) -> String {
    let ppr_xml = if ppr.is_empty() {
        String::new()
    } else {
        format!("<w:pPr>{ppr}</w:pPr>")
    };
    if comment_ids.is_empty() {
        format!("<w:p>{ppr_xml}{content}</w:p>")
    } else {
        let starts: String = comment_ids
            .iter()
            .map(|id| format!(r#"<w:commentRangeStart w:id="{id}"/>"#))
            .collect();
        let ends: String = comment_ids
            .iter()
            .map(|id| {
                format!(
                    r#"<w:commentRangeEnd w:id="{id}"/><w:r><w:commentReference w:id="{id}"/></w:r>"#
                )
            })
            .collect();
        format!("<w:p>{ppr_xml}{starts}{content}{ends}</w:p>")
    }
}

fn align_xml(props: &BTreeMap<String, String>) -> &'static str {
    match props.get("align").map(String::as_str) {
        Some("center") => r#"<w:jc w:val="center"/>"#,
        Some("right") => r#"<w:jc w:val="right"/>"#,
        _ => "",
    }
}

fn indent_level(props: &BTreeMap<String, String>) -> i32 {
    props
        .get("indent")
        .and_then(|s| s.parse::<i32>().ok())
        .unwrap_or(0)
        .clamp(0, 8)
}

fn table_xml(rows: &[Vec<String>], props: &BTreeMap<String, String>) -> String {
    if rows.is_empty() || rows[0].is_empty() {
        return String::new();
    }
    let cols = rows[0].len();
    let default_w = (9026 / cols.max(1)).max(600);
    let widths: Vec<usize> = props
        .get("tableWidths")
        .and_then(|raw| serde_json::from_str::<Vec<Option<f64>>>(raw).ok())
        .filter(|arr| arr.len() == cols)
        .map(|arr| {
            arr.into_iter()
                .map(|v| {
                    v.filter(|x| x.is_finite() && *x > 0.0)
                        .map(|px| (px * 15.0).round() as usize)
                        .unwrap_or(default_w)
                })
                .collect()
        })
        .unwrap_or_else(|| vec![default_w; cols]);

    let grid: String = widths
        .iter()
        .map(|w| format!(r#"<w:gridCol w:w="{w}"/>"#))
        .collect();
    let header = props.get("tableHeader").map(String::as_str) != Some("none");
    let header_col = props.get("tableHeaderColumn").map(String::as_str) == Some("column");
    let look_val = 0x400 | if header { 0x20 } else { 0 } | if header_col { 0x80 } else { 0 };

    // Optional merges: [[r, c, rs, cs], ...]
    let merges: Vec<[usize; 4]> = props
        .get("tableMerges")
        .and_then(|raw| serde_json::from_str::<Vec<[usize; 4]>>(raw).ok())
        .unwrap_or_default()
        .into_iter()
        .filter(|&[r, c, rs, cs]| {
            rs >= 1
                && cs >= 1
                && rs + cs >= 3
                && r + rs <= rows.len()
                && c + cs <= cols
        })
        .collect();
    let mut covers: HashMap<(usize, usize), [usize; 4]> = HashMap::new();
    for m in merges {
        for y in m[0]..m[0] + m[2] {
            for x in m[1]..m[1] + m[3] {
                covers.insert((y, x), m);
            }
        }
    }

    let mut body = String::new();
    for (r, row) in rows.iter().enumerate() {
        body.push_str("<w:tr>");
        if r == 0 && header {
            body.push_str("<w:trPr><w:tblHeader/></w:trPr>");
        }
        for (c, cell) in row.iter().enumerate() {
            let merge = covers.get(&(r, c)).copied();
            if let Some(m) = merge {
                if c != m[1] {
                    continue;
                }
            }
            let span = merge.map(|m| m[3]).unwrap_or(1);
            let vertical = match merge {
                Some(m) if m[2] > 1 => {
                    if r == m[0] {
                        r#"<w:vMerge w:val="restart"/>"#
                    } else {
                        "<w:vMerge/>"
                    }
                }
                _ => "",
            };
            let heading = (header && r == 0) || (header_col && c == 0);
            let width: usize = widths[c..(c + span).min(widths.len())].iter().sum();
            let fill = if heading { "F5F6F7" } else { "" };
            let span_xml = if span > 1 {
                format!(r#"<w:gridSpan w:val="{span}"/>"#)
            } else {
                String::new()
            };
            let fill_xml = if !fill.is_empty() {
                format!(r#"<w:shd w:val="clear" w:color="auto" w:fill="{fill}"/>"#)
            } else {
                String::new()
            };
            let rpr = if heading {
                "<w:rPr><w:b/><w:bCs/></w:rPr>"
            } else {
                ""
            };
            let paras: String = cell
                .split('\n')
                .map(|line| {
                    let run = if line.is_empty() {
                        String::new()
                    } else {
                        format!("<w:r>{rpr}{}</w:r>", text_content_xml(line))
                    };
                    paragraph_xml("", &run, &[])
                })
                .collect();
            let _ = write!(
                body,
                r#"<w:tc><w:tcPr><w:tcW w:w="{width}" w:type="dxa"/>{span_xml}{vertical}{fill_xml}</w:tcPr>{paras}</w:tc>"#
            );
        }
        body.push_str("</w:tr>");
    }

    format!(
        r#"<w:tbl><w:tblPr><w:tblStyle w:val="OpenLarkTable"/><w:tblW w:w="0" w:type="auto"/><w:tblLook w:val="{look_val:04X}" w:firstRow="{}" w:lastRow="0" w:firstColumn="{}" w:lastColumn="0" w:noHBand="0" w:noVBand="1"/></w:tblPr><w:tblGrid>{grid}</w:tblGrid>{body}</w:tbl>"#,
        usize::from(header),
        usize::from(header_col),
    )
}

fn styles_xml() -> String {
    let heading = |n: usize, size: usize| -> String {
        let before = if n <= 2 { 360 } else { 240 };
        format!(
            r#"<w:style w:type="paragraph" w:styleId="Heading{n}"><w:name w:val="heading {n}"/><w:basedOn w:val="Normal"/><w:next w:val="Normal"/><w:uiPriority w:val="9"/><w:qFormat/><w:pPr><w:keepNext/><w:keepLines/><w:spacing w:before="{before}" w:after="120"/><w:outlineLvl w:val="{}"/></w:pPr><w:rPr><w:b/><w:bCs/><w:sz w:val="{size}"/><w:szCs w:val="{size}"/></w:rPr></w:style>"#,
            n - 1
        )
    };
    let headings: String = [
        (1, 40),
        (2, 32),
        (3, 28),
        (4, 26),
        (5, 24),
        (6, 22),
        (7, 22),
        (8, 20),
        (9, 20),
    ]
    .into_iter()
    .map(|(n, sz)| heading(n, sz))
    .collect();
    let mono = format!(
        r#"<w:rFonts w:ascii="{MONO_FONT}" w:hAnsi="{MONO_FONT}" w:cs="{MONO_FONT}"/>"#
    );
    format!(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<w:styles xmlns:w="{NS_W}"><w:docDefaults><w:rPrDefault><w:rPr><w:rFonts w:ascii="Calibri" w:eastAsia="Microsoft YaHei" w:hAnsi="Calibri" w:cs="Calibri"/><w:sz w:val="22"/><w:szCs w:val="22"/><w:lang w:val="en-US" w:eastAsia="zh-CN"/></w:rPr></w:rPrDefault><w:pPrDefault><w:pPr><w:spacing w:after="120" w:line="300" w:lineRule="auto"/></w:pPr></w:pPrDefault></w:docDefaults>
<w:style w:type="paragraph" w:default="1" w:styleId="Normal"><w:name w:val="Normal"/><w:qFormat/></w:style>
<w:style w:type="character" w:default="1" w:styleId="DefaultParagraphFont"><w:name w:val="Default Paragraph Font"/><w:uiPriority w:val="1"/><w:semiHidden/></w:style>
<w:style w:type="table" w:default="1" w:styleId="TableNormal"><w:name w:val="Normal Table"/><w:semiHidden/><w:tblPr><w:tblInd w:w="0" w:type="dxa"/><w:tblCellMar><w:top w:w="0" w:type="dxa"/><w:left w:w="108" w:type="dxa"/><w:bottom w:w="0" w:type="dxa"/><w:right w:w="108" w:type="dxa"/></w:tblCellMar></w:tblPr></w:style>
<w:style w:type="paragraph" w:styleId="Title"><w:name w:val="Title"/><w:basedOn w:val="Normal"/><w:next w:val="Normal"/><w:qFormat/><w:pPr><w:spacing w:after="240"/></w:pPr><w:rPr><w:b/><w:bCs/><w:sz w:val="52"/><w:szCs w:val="52"/></w:rPr></w:style>
{headings}
<w:style w:type="paragraph" w:styleId="Quote"><w:name w:val="Quote"/><w:basedOn w:val="Normal"/><w:qFormat/><w:pPr><w:pBdr><w:left w:val="single" w:sz="18" w:space="8" w:color="BBBFC4"/></w:pBdr><w:ind w:left="240"/></w:pPr><w:rPr><w:color w:val="646A73"/></w:rPr></w:style>
<w:style w:type="paragraph" w:styleId="ListParagraph"><w:name w:val="List Paragraph"/><w:basedOn w:val="Normal"/><w:qFormat/><w:pPr><w:spacing w:after="60"/><w:contextualSpacing/></w:pPr></w:style>
<w:style w:type="paragraph" w:customStyle="1" w:styleId="OpenLarkTodo"><w:name w:val="OpenLark Todo"/><w:basedOn w:val="Normal"/><w:pPr><w:spacing w:after="60"/></w:pPr></w:style>
<w:style w:type="paragraph" w:customStyle="1" w:styleId="OpenLarkCode"><w:name w:val="OpenLark Code"/><w:basedOn w:val="Normal"/><w:pPr><w:shd w:val="clear" w:color="auto" w:fill="F5F6F7"/><w:spacing w:after="120" w:line="240" w:lineRule="auto"/></w:pPr><w:rPr>{mono}<w:sz w:val="20"/><w:szCs w:val="20"/></w:rPr></w:style>
<w:style w:type="paragraph" w:customStyle="1" w:styleId="OpenLarkMath"><w:name w:val="OpenLark Math"/><w:basedOn w:val="Normal"/><w:pPr><w:jc w:val="center"/></w:pPr><w:rPr>{mono}</w:rPr></w:style>
<w:style w:type="paragraph" w:customStyle="1" w:styleId="OpenLarkDiagram"><w:name w:val="OpenLark Diagram"/><w:basedOn w:val="OpenLarkCode"/></w:style>
<w:style w:type="paragraph" w:customStyle="1" w:styleId="OpenLarkCallout"><w:name w:val="OpenLark Callout"/><w:basedOn w:val="Normal"/><w:pPr><w:ind w:left="120" w:right="120"/></w:pPr></w:style>
<w:style w:type="paragraph" w:customStyle="1" w:styleId="OpenLarkDivider"><w:name w:val="OpenLark Divider"/><w:basedOn w:val="Normal"/></w:style>
<w:style w:type="paragraph" w:styleId="Caption"><w:name w:val="caption"/><w:basedOn w:val="Normal"/><w:next w:val="Normal"/><w:qFormat/><w:rPr><w:color w:val="8F959E"/><w:sz w:val="18"/><w:szCs w:val="18"/></w:rPr></w:style>
<w:style w:type="character" w:styleId="Hyperlink"><w:name w:val="Hyperlink"/><w:basedOn w:val="DefaultParagraphFont"/><w:rPr><w:color w:val="245BDB"/><w:u w:val="single"/></w:rPr></w:style>
<w:style w:type="character" w:customStyle="1" w:styleId="OpenLarkInlineCode"><w:name w:val="OpenLark Inline Code"/><w:basedOn w:val="DefaultParagraphFont"/><w:rPr>{mono}<w:shd w:val="clear" w:color="auto" w:fill="EFF0F1"/></w:rPr></w:style>
<w:style w:type="character" w:customStyle="1" w:styleId="OpenLarkCalloutIcon"><w:name w:val="OpenLark Callout Icon"/><w:basedOn w:val="DefaultParagraphFont"/></w:style>
<w:style w:type="table" w:customStyle="1" w:styleId="OpenLarkTable"><w:name w:val="OpenLark Table"/><w:basedOn w:val="TableNormal"/><w:tblPr><w:tblBorders><w:top w:val="single" w:sz="4" w:space="0" w:color="DEE0E3"/><w:left w:val="single" w:sz="4" w:space="0" w:color="DEE0E3"/><w:bottom w:val="single" w:sz="4" w:space="0" w:color="DEE0E3"/><w:right w:val="single" w:sz="4" w:space="0" w:color="DEE0E3"/><w:insideH w:val="single" w:sz="4" w:space="0" w:color="DEE0E3"/><w:insideV w:val="single" w:sz="4" w:space="0" w:color="DEE0E3"/></w:tblBorders></w:tblPr></w:style>
</w:styles>"#
    )
}

fn numbering_xml(ordered_nums: &[usize]) -> String {
    let bullet_chars = ["•", "◦", "▪"];
    let ordered_fmts = ["decimal", "lowerLetter", "lowerRoman"];
    let level = |l: usize, fmt: &str, text: &str| -> String {
        format!(
            r#"<w:lvl w:ilvl="{l}"><w:start w:val="1"/><w:numFmt w:val="{fmt}"/><w:lvlText w:val="{}"/><w:lvlJc w:val="left"/><w:pPr><w:ind w:left="{}" w:hanging="{LIST_INDENT}"/></w:pPr></w:lvl>"#,
            escape_xml(text),
            LIST_INDENT * (l as i32 + 1)
        )
    };
    let bullets: String = (0..9)
        .map(|l| level(l, "bullet", bullet_chars[l % 3]))
        .collect();
    let ordered: String = (0..9)
        .map(|l| level(l, ordered_fmts[l % 3], &format!("%{}.", l + 1)))
        .collect();
    let restart: String = (0..9)
        .map(|l| format!(r#"<w:lvlOverride w:ilvl="{l}"><w:startOverride w:val="1"/></w:lvlOverride>"#))
        .collect();
    let extra_nums: String = ordered_nums
        .iter()
        .map(|id| format!(r#"<w:num w:numId="{id}"><w:abstractNumId w:val="1"/>{restart}</w:num>"#))
        .collect();
    format!(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<w:numbering xmlns:w="{NS_W}"><w:abstractNum w:abstractNumId="0"><w:multiLevelType w:val="hybridMultilevel"/>{bullets}</w:abstractNum><w:abstractNum w:abstractNumId="1"><w:multiLevelType w:val="hybridMultilevel"/>{ordered}</w:abstractNum><w:num w:numId="1"><w:abstractNumId w:val="0"/></w:num>{extra_nums}</w:numbering>"#
    )
}

/// Export [`MdBlock`]s into `.docx` bytes with default options.
pub fn build_docx(blocks: &[MdBlock]) -> Result<Vec<u8>> {
    build_docx_with_options(blocks, &DocxExportOptions::default())
}

/// Export [`MdBlock`]s into `.docx` bytes with explicit options.
pub fn build_docx_with_options(blocks: &[MdBlock], options: &DocxExportOptions) -> Result<Vec<u8>> {
    let mut w = DocxWriter::new(options);
    let mut all_blocks = blocks.to_vec();
    if !all_blocks.iter().any(|b| b.kind == "title") {
        if let Some(ref title) = options.title {
            if !title.is_empty() {
                all_blocks.insert(0, MdBlock::plain("title", title.clone()));
            }
        }
    }

    let mut body = String::new();
    let mut ordered_num = 0usize;
    let mut in_list = false;

    for (idx, block) in all_blocks.iter().enumerate() {
        let spans: Vec<MdSpan> = if block.spans.is_empty() && !block.text.is_empty() {
            vec![MdSpan::plain(block.text.clone())]
        } else {
            block
                .spans
                .iter()
                .filter(|s| !s.text.is_empty())
                .cloned()
                .collect()
        };
        let text: String = spans.iter().map(|s| s.text.as_str()).collect();
        let comment_ids = w.take_block_comments(idx);
        let is_list = matches!(block.kind.as_str(), "bullet" | "ordered" | "todo");
        if !is_list {
            in_list = false;
            ordered_num = 0;
        }

        if let Some(lvl_str) = block.kind.strip_prefix('h') {
            if let Ok(lvl) = lvl_str.parse::<usize>() {
                if (1..=9).contains(&lvl) {
                    let runs = w.runs(&spans, "");
                    body.push_str(&paragraph_xml(
                        &format!(r#"<w:pStyle w:val="Heading{lvl}"/>{}"#, align_xml(&block.props)),
                        &runs,
                        &comment_ids,
                    ));
                    continue;
                }
            }
        }

        match block.kind.as_str() {
            "title" => {
                if !text.trim().is_empty() {
                    let runs = w.runs(&spans, "");
                    body.push_str(&paragraph_xml(
                        r#"<w:pStyle w:val="Title"/>"#,
                        &runs,
                        &comment_ids,
                    ));
                }
            }
            "bullet" => {
                let runs = w.runs(&spans, "");
                body.push_str(&paragraph_xml(
                    &format!(
                        r#"<w:pStyle w:val="ListParagraph"/><w:numPr><w:ilvl w:val="{}"/><w:numId w:val="1"/></w:numPr>{}"#,
                        indent_level(&block.props),
                        align_xml(&block.props)
                    ),
                    &runs,
                    &comment_ids,
                ));
            }
            "ordered" => {
                if !in_list || ordered_num == 0 {
                    ordered_num = w.nums.len() + 2;
                    w.nums.push(ordered_num);
                }
                let runs = w.runs(&spans, "");
                body.push_str(&paragraph_xml(
                    &format!(
                        r#"<w:pStyle w:val="ListParagraph"/><w:numPr><w:ilvl w:val="{}"/><w:numId w:val="{ordered_num}"/></w:numPr>{}"#,
                        indent_level(&block.props),
                        align_xml(&block.props)
                    ),
                    &runs,
                    &comment_ids,
                ));
            }
            "todo" => {
                let level = indent_level(&block.props);
                let box_ch = if block.props.get("checked").map(String::as_str) == Some("true") {
                    TODO_CHECKED
                } else {
                    TODO_UNCHECKED
                };
                let prefix = w.run(&format!("{box_ch} "), &BTreeMap::new(), "", false);
                let runs = w.runs(&spans, "");
                body.push_str(&paragraph_xml(
                    &format!(
                        r#"<w:pStyle w:val="OpenLarkTodo"/><w:ind w:left="{}" w:hanging="{LIST_INDENT}"/>{}"#,
                        LIST_INDENT * (level + 1),
                        align_xml(&block.props)
                    ),
                    &format!("{prefix}{runs}"),
                    &comment_ids,
                ));
            }
            "quote" => {
                let runs = w.runs(&spans, "");
                body.push_str(&paragraph_xml(
                    &format!(r#"<w:pStyle w:val="Quote"/>{}"#, align_xml(&block.props)),
                    &runs,
                    &comment_ids,
                ));
            }
            "callout" => {
                let c_idx = block
                    .props
                    .get("color")
                    .and_then(|s| s.parse::<usize>().ok())
                    .unwrap_or(0);
                let (fill, border) = CALLOUT_COLORS.get(c_idx).copied().unwrap_or(CALLOUT_COLORS[0]);
                let b_attr = format!(
                    r#"w:val="single" w:sz="6" w:space="4" w:color="{}""#,
                    &border[1..]
                );
                let icon = match block.props.get("emoji").filter(|s| !s.is_empty()) {
                    Some(emoji) => w.run(
                        &format!("{emoji} "),
                        &BTreeMap::new(),
                        r#"<w:rStyle w:val="OpenLarkCalloutIcon"/>"#,
                        false,
                    ),
                    None => String::new(),
                };
                let runs = w.runs(&spans, "");
                body.push_str(&paragraph_xml(
                    &format!(
                        r#"<w:pStyle w:val="OpenLarkCallout"/><w:pBdr><w:top {b_attr}/><w:left {b_attr}/><w:bottom {b_attr}/><w:right {b_attr}/></w:pBdr><w:shd w:val="clear" w:color="auto" w:fill="{}"/>{}"#,
                        &fill[1..],
                        align_xml(&block.props)
                    ),
                    &format!("{icon}{runs}"),
                    &comment_ids,
                ));
            }
            "code" | "math" | "diagram" => {
                let style_id = match block.kind.as_str() {
                    "math" => "OpenLarkMath",
                    "diagram" => "OpenLarkDiagram",
                    _ => "OpenLarkCode",
                };
                let raw = if !block.text.is_empty() {
                    block.text.as_str()
                } else {
                    text.as_str()
                };
                let content = if raw.is_empty() {
                    String::new()
                } else {
                    format!(
                        r#"<w:r><w:rPr><w:rFonts w:ascii="{MONO_FONT}" w:hAnsi="{MONO_FONT}" w:cs="{MONO_FONT}"/></w:rPr>{}</w:r>"#,
                        text_content_xml(raw)
                    )
                };
                body.push_str(&paragraph_xml(
                    &format!(r#"<w:pStyle w:val="{style_id}"/>"#),
                    &content,
                    &comment_ids,
                ));
            }
            "divider" => {
                body.push_str(&paragraph_xml(
                    r#"<w:pStyle w:val="OpenLarkDivider"/><w:pBdr><w:bottom w:val="single" w:sz="6" w:space="1" w:color="DEE0E3"/></w:pBdr>"#,
                    "",
                    &comment_ids,
                ));
            }
            "table" => {
                if let Some(rows) = markdown_table_rows(block.props.get("tableData").map(String::as_str)) {
                    body.push_str(&table_xml(&rows, &block.props));
                    body.push_str(&paragraph_xml("", "", &comment_ids));
                }
            }
            "image" => {
                let img = block
                    .props
                    .get("fileId")
                    .and_then(|id| options.images.get(id));
                let name = block
                    .props
                    .get("name")
                    .map(String::as_str)
                    .unwrap_or("图片");
                let width_pct = block
                    .props
                    .get("imageWidth")
                    .and_then(|s| s.parse::<f64>().ok())
                    .filter(|w| w.is_finite() && *w > 0.0)
                    .map(|w| w.clamp(10.0, 100.0));
                let align_prop = match block.props.get("align").map(String::as_str) {
                    Some("left") => "left",
                    Some("right") => "right",
                    _ => "center",
                };
                let p_align = if align_prop == "center" {
                    r#"<w:jc w:val="center"/>"#
                } else if align_prop == "right" {
                    r#"<w:jc w:val="right"/>"#
                } else {
                    ""
                };
                let content = if let Some(image_data) = img {
                    w.image(image_data, name, width_pct)
                } else {
                    w.run(&format!("[图片：{name}]"), &BTreeMap::new(), "", false)
                };
                body.push_str(&paragraph_xml(p_align, &content, &comment_ids));
                if let Some(cap) = block.props.get("caption").filter(|s| !s.is_empty()) {
                    let cap_run = w.run(cap, &BTreeMap::new(), "", false);
                    body.push_str(&paragraph_xml(
                        &format!(r#"<w:pStyle w:val="Caption"/>{p_align}"#),
                        &cap_run,
                        &[],
                    ));
                }
            }
            _ => {
                let runs = w.runs(&spans, "");
                body.push_str(&paragraph_xml(align_xml(&block.props), &runs, &comment_ids));
            }
        }
        if is_list {
            in_list = true;
        }
    }

    let unplaced = w.take_unplaced_comments();
    if !unplaced.is_empty() {
        body.push_str(&paragraph_xml("", "", &unplaced));
    }

    let mut sect_refs = String::new();
    if let Some(ref hid) = w.header_rel_id {
        let _ = write!(sect_refs, r#"<w:headerReference w:type="default" r:id="{hid}"/>"#);
    }
    if let Some(ref fid) = w.footer_rel_id {
        let _ = write!(sect_refs, r#"<w:footerReference w:type="default" r:id="{fid}"/>"#);
    }

    let document_xml = format!(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<w:document xmlns:w="{NS_W}" xmlns:r="{NS_R}" xmlns:wp="{NS_WP}" xmlns:a="{NS_A}" xmlns:pic="{NS_PIC}"><w:body>{body}<w:sectPr>{sect_refs}<w:pgSz w:w="11906" w:h="16838"/><w:pgMar w:top="1440" w:right="1440" w:bottom="1440" w:left="1440" w:header="851" w:footer="992" w:gutter="0"/></w:sectPr></w:body></w:document>"#
    );

    let title = options
        .title
        .as_deref()
        .or_else(|| {
            all_blocks
                .iter()
                .find(|b| b.kind == "title")
                .map(|b| b.text.as_str())
        })
        .unwrap_or("");
    let now = options
        .timestamp
        .as_deref()
        .unwrap_or("2026-01-01T00:00:00Z");

    let mut media_exts = BTreeSet::new();
    for m in &w.media {
        media_exts.insert(m.ext);
    }
    let media_types: String = media_exts
        .iter()
        .map(|ext| format!(r#"<Default Extension="{ext}" ContentType="image/{ext}"/>"#))
        .collect();
    let extra_overrides = format!(
        "{}{}{}",
        if !w.comments.is_empty() {
            r#"<Override PartName="/word/comments.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.comments+xml"/>"#
        } else {
            ""
        },
        if w.header_rel_id.is_some() {
            r#"<Override PartName="/word/header1.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.header+xml"/>"#
        } else {
            ""
        },
        if w.footer_rel_id.is_some() {
            r#"<Override PartName="/word/footer1.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.footer+xml"/>"#
        } else {
            ""
        },
    );

    let content_types = format!(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Default Extension="xml" ContentType="application/xml"/>{media_types}<Override PartName="/word/document.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml"/><Override PartName="/word/styles.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.styles+xml"/><Override PartName="/word/numbering.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.numbering+xml"/><Override PartName="/word/settings.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.settings+xml"/>{extra_overrides}<Override PartName="/docProps/core.xml" ContentType="application/vnd.openxmlformats-package.core-properties+xml"/><Override PartName="/docProps/app.xml" ContentType="application/vnd.openxmlformats-officedocument.extended-properties+xml"/></Types>"#
    );

    let root_rels = format!(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="{NS_PKG_REL}"><Relationship Id="rId1" Type="{REL_DOC}" Target="word/document.xml"/><Relationship Id="rId2" Type="http://schemas.openxmlformats.org/package/2006/relationships/metadata/core-properties" Target="docProps/core.xml"/><Relationship Id="rId3" Type="{REL_BASE}/extended-properties" Target="docProps/app.xml"/></Relationships>"#
    );
    let doc_rels_items: String = w
        .rels
        .iter()
        .map(|r| {
            let ext_attr = if r.external { r#" TargetMode="External""# } else { "" };
            format!(
                r#"<Relationship Id="{}" Type="{}" Target="{}"{ext_attr}/>"#,
                r.id,
                r.rel_type,
                escape_xml(&r.target)
            )
        })
        .collect();
    let doc_rels = format!(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="{NS_PKG_REL}">{doc_rels_items}</Relationships>"#
    );
    let core_xml = format!(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<cp:coreProperties xmlns:cp="http://schemas.openxmlformats.org/package/2006/metadata/core-properties" xmlns:dc="http://purl.org/dc/elements/1.1/" xmlns:dcterms="http://purl.org/dc/terms/" xmlns:xsi="http://www.w3.org/2001/XMLSchema-instance"><dc:title>{}</dc:title><dc:creator>OpenLark</dc:creator><dcterms:created xsi:type="dcterms:W3CDTF">{now}</dcterms:created><dcterms:modified xsi:type="dcterms:W3CDTF">{now}</dcterms:modified></cp:coreProperties>"#,
        escape_xml(title)
    );
    let app_xml = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Properties xmlns="http://schemas.openxmlformats.org/officeDocument/2006/extended-properties"><Application>OpenLark</Application></Properties>"#;
    let settings_xml = format!(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<w:settings xmlns:w="{NS_W}"><w:defaultTabStop w:val="420"/><w:compat><w:compatSetting w:name="compatibilityMode" w:uri="http://schemas.microsoft.com/office/word" w:val="15"/></w:compat></w:settings>"#
    );

    let mut entries = vec![
        ZipEntryInput::new("[Content_Types].xml", content_types.into_bytes()),
        ZipEntryInput::new("_rels/.rels", root_rels.into_bytes()),
        ZipEntryInput::new("docProps/core.xml", core_xml.into_bytes()),
        ZipEntryInput::new("docProps/app.xml", app_xml.as_bytes().to_vec()),
        ZipEntryInput::new("word/document.xml", document_xml.into_bytes()),
        ZipEntryInput::new("word/styles.xml", styles_xml().into_bytes()),
        ZipEntryInput::new("word/numbering.xml", numbering_xml(&w.nums).into_bytes()),
        ZipEntryInput::new("word/settings.xml", settings_xml.into_bytes()),
        ZipEntryInput::new("word/_rels/document.xml.rels", doc_rels.into_bytes()),
    ];

    if !w.comments.is_empty() {
        let items: String = w
            .comments
            .iter()
            .map(|c| {
                let author = if c.comment.author.trim().is_empty() {
                    "协作者"
                } else {
                    c.comment.author.trim()
                };
                let initials: String = author.chars().take(2).collect();
                let date = c.comment.date.as_deref().unwrap_or(now);
                let prefix = if c.comment.resolved { "[已解决] " } else { "" };
                let paras: String = c
                    .comment
                    .body
                    .split('\n')
                    .enumerate()
                    .map(|(i, line)| {
                        let full = if i == 0 {
                            format!("{prefix}{line}")
                        } else {
                            line.to_string()
                        };
                        format!("<w:p><w:r>{}</w:r></w:p>", text_content_xml(&full))
                    })
                    .collect();
                format!(
                    r#"<w:comment w:id="{}" w:author="{}" w:date="{}" w:initials="{}">{paras}</w:comment>"#,
                    c.cid,
                    escape_xml(author),
                    escape_xml(date),
                    escape_xml(&initials)
                )
            })
            .collect();
        let xml = format!(
            r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<w:comments xmlns:w="{NS_W}">{items}</w:comments>"#
        );
        entries.push(ZipEntryInput::new("word/comments.xml", xml.into_bytes()));
    }

    if let Some(ref hdr) = options.header_text {
        if !hdr.trim().is_empty() {
            let xml = format!(
                r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<w:hdr xmlns:w="{NS_W}"><w:p><w:pPr><w:jc w:val="right"/><w:pBdr><w:bottom w:val="single" w:sz="4" w:space="4" w:color="E5E6EB"/></w:pBdr></w:pPr><w:r><w:rPr><w:color w:val="8F959E"/><w:sz w:val="18"/><w:szCs w:val="18"/></w:rPr>{}</w:r></w:p></w:hdr>"#,
                text_content_xml(hdr.trim())
            );
            entries.push(ZipEntryInput::new("word/header1.xml", xml.into_bytes()));
        }
    }

    if w.footer_rel_id.is_some() {
        let muted = r#"<w:rPr><w:color w:val="8F959E"/><w:sz w:val="18"/><w:szCs w:val="18"/></w:rPr>"#;
        let mut runs = String::new();
        if let Some(ref ftr) = options.footer_text {
            if !ftr.trim().is_empty() {
                let _ = write!(runs, "<w:r>{muted}{}</w:r>", text_content_xml(ftr.trim()));
            }
        }
        if options.include_page_numbers {
            if !runs.is_empty() {
                let _ = write!(runs, "<w:r>{muted}{}</w:r>", text_content_xml("  ·  "));
            }
            let _ = write!(
                runs,
                r#"<w:r>{muted}{}</w:r><w:fldSimple w:instr=" PAGE "><w:r>{muted}<w:t>1</w:t></w:r></w:fldSimple><w:r>{muted}{}</w:r><w:fldSimple w:instr=" NUMPAGES "><w:r>{muted}<w:t>1</w:t></w:r></w:fldSimple><w:r>{muted}{}</w:r>"#,
                text_content_xml("第 "),
                text_content_xml(" 页 / 共 "),
                text_content_xml(" 页"),
            );
        }
        let xml = format!(
            r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<w:ftr xmlns:w="{NS_W}"><w:p><w:pPr><w:jc w:val="center"/><w:pBdr><w:top w:val="single" w:sz="4" w:space="4" w:color="E5E6EB"/></w:pBdr></w:pPr>{runs}</w:p></w:ftr>"#
        );
        entries.push(ZipEntryInput::new("word/footer1.xml", xml.into_bytes()));
    }

    for m in w.media {
        entries.push(ZipEntryInput::new(format!("word/media/{}", m.name), m.data));
    }

    create_zip_with_options(
        &entries,
        ZipCreateOptions {
            compression: options.compression,
            ..Default::default()
        },
    )
}

// ---------- DOCX import ----------

fn docx_ns_map() -> &'static [(&'static str, &'static str)] {
    &[
        (NS_W, "w"),
        (NS_R, "r"),
        (NS_WP, "wp"),
        (NS_A, "a"),
        (NS_MC, "mc"),
        (NS_PKG_REL, ""),
        (NS_XML, "xml"),
    ]
}

fn rel_target(base: &str, target: &str) -> String {
    if let Some(stripped) = target.strip_prefix('/') {
        return stripped.to_string();
    }
    let mut parts: Vec<&str> = base.split('/').collect();
    parts.pop();
    for seg in target.split('/') {
        if seg == ".." {
            parts.pop();
        } else if !seg.is_empty() && seg != "." {
            parts.push(seg);
        }
    }
    parts.join("/")
}

struct StyleInfo {
    id: String,
    name: String,
    based_on: Option<String>,
    p_pr: Option<XmlElement>,
    r_pr: Option<XmlElement>,
}

fn parse_styles(xml: Option<&XmlElement>) -> HashMap<String, StyleInfo> {
    let mut map = HashMap::new();
    for style in children(xml, Some("w:style")) {
        let Some(id) = style.attr("w:styleId") else {
            continue;
        };
        let name = child(Some(style), "w:name")
            .and_then(|n| n.attr("w:val"))
            .unwrap_or("")
            .to_ascii_lowercase();
        let based_on = child(Some(style), "w:basedOn")
            .and_then(|n| n.attr("w:val"))
            .map(ToString::to_string);
        map.insert(
            id.to_string(),
            StyleInfo {
                id: id.to_string(),
                name,
                based_on,
                p_pr: child(Some(style), "w:pPr").cloned(),
                r_pr: child(Some(style), "w:rPr").cloned(),
            },
        );
    }
    map
}

fn style_chain<'a>(styles: &'a HashMap<String, StyleInfo>, start: Option<&str>) -> Vec<&'a StyleInfo> {
    let mut chain = Vec::new();
    let mut seen = HashSet::new();
    let mut cur = start;
    while let Some(id) = cur {
        if !seen.insert(id) || chain.len() >= 16 {
            break;
        }
        let Some(s) = styles.get(id) else {
            break;
        };
        chain.push(s);
        cur = s.based_on.as_deref();
    }
    chain
}

fn parse_numbering(xml: Option<&XmlElement>) -> HashMap<String, HashMap<i32, String>> {
    let mut abstract_nums: HashMap<String, HashMap<i32, String>> = HashMap::new();
    for a in children(xml, Some("w:abstractNum")) {
        let mut levels = HashMap::new();
        for lvl in children(Some(a), Some("w:lvl")) {
            let ilvl: i32 = lvl.attr("w:ilvl").and_then(|v| v.parse().ok()).unwrap_or(0);
            let fmt = child(Some(lvl), "w:numFmt")
                .and_then(|n| n.attr("w:val"))
                .unwrap_or("decimal")
                .to_string();
            levels.insert(ilvl, fmt);
        }
        abstract_nums.insert(a.attr("w:abstractNumId").unwrap_or("").to_string(), levels);
    }

    let mut formats = HashMap::new();
    for num in children(xml, Some("w:num")) {
        let abs_id = child(Some(num), "w:abstractNumId")
            .and_then(|n| n.attr("w:val"))
            .unwrap_or("");
        let mut levels = abstract_nums.get(abs_id).cloned().unwrap_or_default();
        for ov in children(Some(num), Some("w:lvlOverride")) {
            let ilvl: i32 = ov.attr("w:ilvl").and_then(|v| v.parse().ok()).unwrap_or(0);
            if let Some(fmt) = child(child(Some(ov), "w:lvl"), "w:numFmt").and_then(|n| n.attr("w:val")) {
                levels.insert(ilvl, fmt.to_string());
            }
        }
        formats.insert(num.attr("w:numId").unwrap_or("").to_string(), levels);
    }
    formats
}

fn w_on(el: &XmlElement) -> bool {
    !matches!(
        el.attr("w:val").map(|v| v.to_ascii_lowercase()).as_deref(),
        Some("0" | "false" | "off" | "none")
    )
}

fn is_mono_font(name: &str) -> bool {
    matches!(
        name.trim().to_ascii_lowercase().as_str(),
        "consolas"
            | "courier"
            | "courier new"
            | "menlo"
            | "monaco"
            | "source code pro"
            | "fira code"
            | "jetbrains mono"
            | "sf mono"
            | "lucida console"
            | "monospace"
    )
}

fn highlight_color(name: &str) -> Option<&'static str> {
    match name {
        "yellow" => Some("#FFF67A"),
        "green" => Some("#B7EDB1"),
        "cyan" => Some("#BACEFD"),
        "magenta" => Some("#F8DEF8"),
        "blue" => Some("#4E83FD"),
        "red" => Some("#F76964"),
        "darkBlue" => Some("#245BDB"),
        "darkCyan" => Some("#4E83FD"),
        "darkGreen" => Some("#62D256"),
        "darkMagenta" => Some("#935AF6"),
        "darkRed" => Some("#D83931"),
        "darkYellow" => Some("#FFA53D"),
        "darkGray" => Some("#BBBFC4"),
        "lightGray" => Some("#DEE0E3"),
        "black" => Some("#1F2329"),
        _ => None,
    }
}

fn extract_plain_xml_text(root: &XmlElement, skip_page_fields: bool) -> String {
    let mut lines = Vec::new();
    fn walk_node(node: &XmlElement, line: &mut String, in_instr: &mut bool, skip_page: bool) {
        for c in &node.children {
            let XmlNode::Element(el) = c else {
                continue;
            };
            match el.name.as_str() {
                "w:fldSimple" => {
                    let instr = el.attr("w:instr").unwrap_or("").trim().to_ascii_uppercase();
                    if skip_page && (instr.starts_with("PAGE") || instr.starts_with("NUMPAGES")) {
                        continue;
                    }
                    walk_node(el, line, in_instr, skip_page);
                }
                "w:fldChar" => match el.attr("w:fldCharType") {
                    Some("begin") => *in_instr = true,
                    Some("separate" | "end") => *in_instr = false,
                    _ => {}
                },
                "w:instrText" | "w:del" | "w:moveFrom" => {}
                "w:t" if !*in_instr => {
                    for tc in &el.children {
                        if let XmlNode::Text(t) = tc {
                            line.push_str(t);
                        }
                    }
                }
                "w:br" | "w:cr" if !*in_instr => line.push('\n'),
                "w:tab" if !*in_instr => line.push(' '),
                _ => walk_node(el, line, in_instr, skip_page),
            }
        }
    }
    fn find_paras(node: &XmlElement, lines: &mut Vec<String>, skip_page: bool) {
        for el in node.child_elements() {
            if el.name == "w:p" {
                let mut line = String::new();
                let mut in_instr = false;
                walk_node(el, &mut line, &mut in_instr, skip_page);
                let clean: String = line.split_whitespace().collect::<Vec<_>>().join(" ");
                if !clean.is_empty() {
                    lines.push(clean);
                }
            } else {
                find_paras(el, lines, skip_page);
            }
        }
    }
    find_paras(root, &mut lines, skip_page_fields);
    lines.join("\n").trim().to_string()
}

fn style_kind(style: &StyleInfo) -> Option<String> {
    match style.id.as_str() {
        "OpenLarkCode" => return Some("jcode".to_string()),
        "OpenLarkMath" => return Some("math".to_string()),
        "OpenLarkDiagram" => return Some("diagram".to_string()),
        "OpenLarkCallout" => return Some("callout".to_string()),
        "OpenLarkDivider" => return Some("divider".to_string()),
        "OpenLarkTodo" => return Some("todo".to_string()),
        "Title" => return Some("title".to_string()),
        _ => {}
    }
    if let Some(n) = style
        .name
        .strip_prefix("heading ")
        .or_else(|| style.id.strip_prefix("Heading"))
    {
        if let Ok(num) = n.parse::<usize>() {
            if (1..=9).contains(&num) {
                return Some(format!("h{num}"));
            }
        }
    }
    match style.name.as_str() {
        "title" => Some("title".to_string()),
        "quote" | "intense quote" => Some("quote".to_string()),
        "html preformatted" => Some("code".to_string()),
        n if n.split_whitespace().any(|w| w == "code") => Some("code".to_string()),
        n if n.starts_with("list bullet") => Some("bullet".to_string()),
        n if n.starts_with("list number") => Some("ordered".to_string()),
        _ => None,
    }
}

struct InlineOut {
    spans: Vec<MdSpan>,
    icon: String,
    has_unhandled_image: bool,
    images: Vec<(usize, String, String, Option<u32>)>,
    text_boxes: Vec<String>,
    comment_refs: Vec<String>,
}

struct FieldState {
    instr: String,
    in_result: bool,
    link: Option<String>,
}

struct DocxReader<'a> {
    styles: HashMap<String, StyleInfo>,
    numbering: HashMap<String, HashMap<i32, String>>,
    rels: HashMap<String, (String, String, bool)>,
    images: &'a BTreeMap<String, DocxImage>,
    body_width_emu: Option<i64>,
    footnotes_map: HashMap<String, String>,
    endnotes_map: HashMap<String, String>,
    comments_map: HashMap<String, (String, Option<String>, String)>,
    warnings: BTreeSet<String>,
    title: Option<String>,
    used_footnotes: Vec<DocxImportedFootnote>,
    used_footnote_keys: HashMap<String, usize>,
    active_comments: HashMap<String, String>,
    comment_quotes: HashMap<String, String>,
    comment_blocks: HashMap<String, usize>,
    referenced_comments: Vec<String>,
    fields: Vec<FieldState>,
}

impl<'a> DocxReader<'a> {
    fn paragraph_kind(&self, p_pr: Option<&XmlElement>) -> (String, Option<(String, i32)>) {
        let style_id = child(p_pr, "w:pStyle").and_then(|e| e.attr("w:val"));
        let chain = style_chain(&self.styles, style_id);
        let mut kind = chain.iter().find_map(|s| style_kind(s));
        let outline = child(p_pr, "w:outlineLvl")
            .and_then(|e| e.attr("w:val"))
            .or_else(|| {
                chain.iter().find_map(|s| {
                    child(s.p_pr.as_ref(), "w:outlineLvl").and_then(|e| e.attr("w:val"))
                })
            });
        if kind.is_none() {
            if let Some(ov) = outline.and_then(|s| s.parse::<usize>().ok()) {
                if ov <= 8 {
                    kind = Some(format!("h{}", ov + 1));
                }
            }
        }
        let num_pr = child(p_pr, "w:numPr")
            .or_else(|| chain.iter().find_map(|s| child(s.p_pr.as_ref(), "w:numPr")));
        let num_id = child(num_pr, "w:numId").and_then(|e| e.attr("w:val"));
        let ilvl = child(num_pr, "w:ilvl")
            .and_then(|e| e.attr("w:val"))
            .and_then(|v| v.parse::<i32>().ok())
            .unwrap_or(0);
        let numbered = match num_id {
            Some(id) if !id.is_empty() && id != "0" => Some((id.to_string(), ilvl)),
            _ => None,
        };
        (kind.unwrap_or_else(|| "paragraph".to_string()), numbered)
    }

    fn run_marks(&self, r_pr: Option<&XmlElement>) -> (BTreeMap<String, String>, bool, bool) {
        let mut marks = BTreeMap::new();
        let style_id = child(r_pr, "w:rStyle").and_then(|e| e.attr("w:val"));
        let chain = style_chain(&self.styles, style_id);
        let icon = style_id == Some("OpenLarkCalloutIcon");
        if style_id == Some("OpenLarkInlineCode")
            || chain
                .iter()
                .any(|s| s.name == "html code" || s.name.split_whitespace().any(|w| w == "code"))
        {
            marks.insert("code".to_string(), "true".to_string());
        }
        let mut props: Vec<&XmlElement> = chain
            .iter()
            .rev()
            .filter_map(|s| s.r_pr.as_ref())
            .collect();
        if let Some(direct) = r_pr {
            props.push(direct);
        }
        let mut hidden = false;
        for p in props {
            for (tag, key) in [
                ("w:b", "bold"),
                ("w:i", "italic"),
                ("w:strike", "strike"),
                ("w:dstrike", "strike"),
            ] {
                if let Some(el) = child(Some(p), tag) {
                    if w_on(el) {
                        marks.insert(key.to_string(), "true".to_string());
                    } else {
                        marks.remove(key);
                    }
                }
            }
            if let Some(u) = child(Some(p), "w:u") {
                if w_on(u) {
                    marks.insert("underline".to_string(), "true".to_string());
                } else {
                    marks.remove("underline");
                }
            }
            if let Some(vanish) = child(Some(p), "w:vanish") {
                hidden = w_on(vanish);
            }
            if let Some(fonts) = child(Some(p), "w:rFonts") {
                let f = fonts
                    .attr("w:ascii")
                    .or_else(|| fonts.attr("w:hAnsi"))
                    .unwrap_or("");
                if is_mono_font(f) {
                    marks.insert("code".to_string(), "true".to_string());
                }
            }
            if let Some(color) = child(Some(p), "w:color").and_then(|e| e.attr("w:val")) {
                if let Some(hex) = hex_color(Some(color)) {
                    if hex != "000000" {
                        marks.insert("color".to_string(), format!("#{hex}"));
                    } else {
                        marks.remove("color");
                    }
                }
            }
            if let Some(fill) = child(Some(p), "w:shd").and_then(|e| e.attr("w:fill")) {
                if let Some(hex) = hex_color(Some(fill)) {
                    if hex != "FFFFFF" {
                        marks.insert("bg".to_string(), format!("#{hex}"));
                    } else {
                        marks.remove("bg");
                    }
                }
            }
            if let Some(hl) = child(Some(p), "w:highlight").and_then(|e| e.attr("w:val")) {
                if let Some(c) = highlight_color(hl) {
                    marks.insert("bg".to_string(), c.to_string());
                } else if hl == "none" {
                    marks.remove("bg");
                }
            }
        }
        if matches!(style_id, Some("Hyperlink" | "OpenLarkInlineCode")) {
            marks.remove("color");
            marks.remove("underline");
            marks.remove("bg");
        }
        (marks, hidden, icon)
    }

    fn inline(&mut self, node: &XmlElement, out: &mut InlineOut, link: Option<&str>) {
        for c in &node.children {
            let XmlNode::Element(el) = c else {
                continue;
            };
            match el.name.as_str() {
                "w:r" => self.run_into(el, out, link),
                "w:hyperlink" => {
                    let rid = el.attr("r:id");
                    let rel_link = rid
                        .and_then(|id| self.rels.get(id))
                        .filter(|(_, _, ext)| *ext)
                        .and_then(|(_, target, _)| safe_docx_link(Some(target.as_str())))
                        .map(ToString::to_string);
                    let next_link = rel_link.as_deref().or(link);
                    self.inline(el, out, next_link);
                }
                "w:fldSimple" => {
                    let instr = el.attr("w:instr").unwrap_or("");
                    let parsed_link = extract_hyperlink_instr(instr)
                        .and_then(|u| safe_docx_link(Some(u)))
                        .map(ToString::to_string);
                    self.inline(el, out, parsed_link.as_deref().or(link));
                }
                "w:sdt" => {
                    let inner = child(Some(el), "w:sdtContent").unwrap_or(el);
                    self.inline(inner, out, link);
                }
                "w:ins" | "w:moveTo" | "w:smartTag" | "w:customXml" | "w:sdtContent" | "w:dir"
                | "w:bdo" => {
                    self.inline(el, out, link);
                }
                "w:del" | "w:moveFrom" => {
                    self.warnings
                        .insert("修订中被删除的内容未导入，插入的修订按已接受处理".to_string());
                }
                "w:commentRangeStart" => {
                    if let Some(cid) = el.attr("w:id").filter(|s| !s.is_empty()) {
                        self.active_comments.insert(cid.to_string(), String::new());
                    }
                }
                "w:commentRangeEnd" => {
                    if let Some(cid) = el.attr("w:id").filter(|s| !s.is_empty()) {
                        if let Some(captured) = self.active_comments.remove(cid) {
                            if !captured.is_empty() {
                                self.comment_quotes.insert(cid.to_string(), captured);
                            }
                        }
                        if self.comments_map.contains_key(cid) {
                            out.comment_refs.push(cid.to_string());
                        }
                    }
                }
                "mc:AlternateContent" => {
                    if let Some(branch) = select_alternate_branch(el) {
                        self.inline(branch, out, link);
                    } else {
                        out.has_unhandled_image = true;
                    }
                }
                _ => {}
            }
        }
    }

    fn run_into(&mut self, r: &XmlElement, out: &mut InlineOut, link: Option<&str>) {
        let (marks, hidden, icon) = self.run_marks(child(Some(r), "w:rPr"));

        let push_text = |text: &str, out: &mut InlineOut, reader: &mut Self| {
            if text.is_empty() || hidden || reader.fields.iter().any(|f| !f.in_result) {
                return;
            }
            if icon {
                out.icon.push_str(text);
                return;
            }
            for val in reader.active_comments.values_mut() {
                if val.chars().count() < 180 {
                    val.push_str(text);
                }
            }
            let field_link = reader
                .fields
                .iter()
                .rev()
                .find_map(|f| if f.in_result { f.link.as_deref() } else { None });
            let href = link.or(field_link);
            let mut m = marks.clone();
            if let Some(u) = href {
                m.insert("link".to_string(), u.to_string());
            }
            let img_at_end = out
                .images
                .last()
                .is_some_and(|(at, _, _, _)| *at == out.spans.len());
            if let Some(prev) = out.spans.last_mut() {
                if !img_at_end && prev.marks == m {
                    prev.text.push_str(text);
                    return;
                }
            }
            out.spans.push(MdSpan {
                text: text.to_string(),
                marks: m,
            });
        };

        for c in &r.children {
            let XmlNode::Element(el) = c else {
                continue;
            };
            match el.name.as_str() {
                "w:t" => {
                    let t = text_content(el);
                    push_text(&t, out, self);
                }
                "w:tab" | "w:ptab" => push_text("\t", out, self),
                "w:br" => {
                    if matches!(el.attr("w:type"), None | Some("textWrapping")) {
                        push_text("\n", out, self);
                    }
                }
                "w:cr" => push_text("\n", out, self),
                "w:noBreakHyphen" => push_text("-", out, self),
                "w:fldChar" => match el.attr("w:fldCharType") {
                    Some("begin") => self.fields.push(FieldState {
                        instr: String::new(),
                        in_result: false,
                        link: None,
                    }),
                    Some("separate") => {
                        if let Some(f) = self.fields.last_mut() {
                            f.in_result = true;
                            if let Some(u) = extract_hyperlink_instr(&f.instr)
                                .and_then(|u| safe_docx_link(Some(u)))
                            {
                                f.link = Some(u.to_string());
                            }
                        }
                    }
                    Some("end") => {
                        self.fields.pop();
                    }
                    _ => {}
                },
                "w:instrText" => {
                    if let Some(f) = self.fields.last_mut() {
                        if !f.in_result {
                            f.instr.push_str(&text_content(el));
                        }
                    }
                }
                "w:drawing" => {
                    if hidden || self.fields.iter().any(|f| !f.in_result) {
                        continue;
                    }
                    let tb_texts = collect_textbox_contents(el);
                    out.text_boxes.extend(tb_texts.iter().cloned());
                    if let Some(rid) = find_non_textbox_blip_rid(el) {
                        if self.images.contains_key(rid) {
                            let descr = find_first_el(el, "wp:docPr")
                                .and_then(|e| e.attr("descr"))
                                .unwrap_or("图片")
                                .chars()
                                .take(200)
                                .collect();
                            let width = find_first_el(el, "wp:extent")
                                .and_then(|e| e.attr("cx"))
                                .and_then(|s| s.parse::<i64>().ok())
                                .zip(self.body_width_emu)
                                .map(|(cx, bw)| {
                                    ((cx as f64 / bw as f64) * 100.0).round().clamp(10.0, 100.0)
                                        as u32
                                });
                            out.images
                                .push((out.spans.len(), rid.to_string(), descr, width));
                        } else if tb_texts.is_empty() {
                            out.has_unhandled_image = true;
                        }
                    } else if tb_texts.is_empty() {
                        out.has_unhandled_image = true;
                    }
                }
                "w:pict" => {
                    if hidden || self.fields.iter().any(|f| !f.in_result) {
                        continue;
                    }
                    let tb_texts = collect_textbox_contents(el);
                    if tb_texts.is_empty() {
                        out.has_unhandled_image = true;
                    } else {
                        out.text_boxes.extend(tb_texts);
                    }
                }
                "w:object" => out.has_unhandled_image = true,
                "w:footnoteReference" | "w:endnoteReference" => {
                    let kind = if el.name == "w:footnoteReference" {
                        "footnote"
                    } else {
                        "endnote"
                    };
                    let note_id = el.attr("w:id").unwrap_or("");
                    let note_text = if kind == "footnote" {
                        self.footnotes_map.get(note_id).cloned()
                    } else {
                        self.endnotes_map.get(note_id).cloned()
                    };
                    if let Some(txt) = note_text {
                        let key = format!("{kind}:{note_id}");
                        let num = if let Some(&n) = self.used_footnote_keys.get(&key) {
                            n
                        } else {
                            self.used_footnotes.push(DocxImportedFootnote {
                                id: note_id.to_string(),
                                kind: kind.to_string(),
                                text: txt,
                            });
                            let n = self.used_footnotes.len();
                            self.used_footnote_keys.insert(key, n);
                            n
                        };
                        let marker = if kind == "footnote" {
                            format!("[注{num}]")
                        } else {
                            format!("[尾注{num}]")
                        };
                        push_text(&marker, out, self);
                    }
                }
                "w:commentReference" => {
                    if let Some(cid) = el.attr("w:id").filter(|s| !s.is_empty()) {
                        if self.comments_map.contains_key(cid) {
                            out.comment_refs.push(cid.to_string());
                        }
                    }
                }
                _ => {}
            }
        }
    }

    fn paragraph(&mut self, p: &XmlElement, blocks: &mut Vec<MdBlock>, last_code: &mut bool) {
        let mut out = InlineOut {
            spans: Vec::new(),
            icon: String::new(),
            has_unhandled_image: false,
            images: Vec::new(),
            text_boxes: Vec::new(),
            comment_refs: Vec::new(),
        };
        self.inline(p, &mut out, None);
        let start_idx = blocks.len();

        if out.images.is_empty() {
            let spans = out.spans;
            let icon = out.icon;
            let has_img = out.has_unhandled_image;
            self.push_paragraph_text(p, blocks, last_code, spans, &icon, has_img);
        } else {
            let p_pr = child(Some(p), "w:pPr");
            let jc = child(p_pr, "w:jc").and_then(|e| e.attr("w:val"));
            let align = match jc {
                Some("center") => "center",
                Some("right" | "end") => "right",
                _ => "left",
            };
            let mut at = 0usize;
            for (img_at, id, name, width) in out.images {
                if img_at > at {
                    self.push_paragraph_text(
                        p,
                        blocks,
                        last_code,
                        out.spans[at..img_at].to_vec(),
                        &out.icon,
                        false,
                    );
                }
                let mut props = BTreeMap::new();
                props.insert("importImageId".to_string(), id);
                props.insert("name".to_string(), name);
                props.insert("align".to_string(), align.to_string());
                if let Some(w) = width {
                    props.insert("imageWidth".to_string(), w.to_string());
                }
                blocks.push(MdBlock {
                    kind: "image".to_string(),
                    text: String::new(),
                    props,
                    spans: Vec::new(),
                });
                *last_code = false;
                at = img_at;
            }
            if at < out.spans.len() {
                self.push_paragraph_text(
                    p,
                    blocks,
                    last_code,
                    out.spans[at..].to_vec(),
                    &out.icon,
                    false,
                );
            }
        }

        if !out.comment_refs.is_empty() && !blocks.is_empty() {
            let target_idx = if blocks.len() > start_idx {
                start_idx
            } else {
                blocks.len() - 1
            };
            for cid in out.comment_refs {
                self.referenced_comments.push(cid.clone());
                self.comment_blocks.entry(cid).or_insert(target_idx);
            }
        }
        for tb in out.text_boxes {
            let mut props = BTreeMap::new();
            props.insert("emoji".to_string(), "📝".to_string());
            let mut b = MdBlock::plain("callout", tb);
            b.props = props;
            blocks.push(b);
            *last_code = false;
        }
    }

    fn push_paragraph_text(
        &mut self,
        p: &XmlElement,
        blocks: &mut Vec<MdBlock>,
        last_code: &mut bool,
        mut spans: Vec<MdSpan>,
        icon: &str,
        has_image: bool,
    ) {
        let p_pr = child(Some(p), "w:pPr");
        let (mut kind, numbered) = self.paragraph_kind(p_pr);
        let text: String = spans.iter().map(|s| s.text.as_str()).collect();
        let mut props = BTreeMap::new();
        if let Some(jc) = child(p_pr, "w:jc").and_then(|e| e.attr("w:val")) {
            if jc == "center" {
                props.insert("align".to_string(), "center".to_string());
            } else if jc == "right" || jc == "end" {
                props.insert("align".to_string(), "right".to_string());
            }
        }

        let was_code = *last_code;
        *last_code = false;

        if kind == "divider" {
            blocks.push(MdBlock::plain("divider", ""));
            return;
        }
        if text.trim().is_empty() {
            if kind == "paragraph"
                && numbered.is_none()
                && child(child(p_pr, "w:pBdr"), "w:bottom").is_some()
                && !has_image
            {
                blocks.push(MdBlock::plain("divider", ""));
            }
            return;
        }
        if kind == "title" {
            if self.title.is_none() {
                self.title = Some(text.trim().to_string());
                return;
            }
            kind = "h1".to_string();
        }
        if matches!(kind.as_str(), "code" | "jcode" | "math" | "diagram") {
            if kind == "code" && was_code {
                if let Some(prev) = blocks.last_mut() {
                    if prev.kind == "code" {
                        prev.text.push('\n');
                        prev.text.push_str(&text);
                        *last_code = true;
                        return;
                    }
                }
            }
            let out_kind = if kind == "jcode" { "code" } else { &kind };
            blocks.push(MdBlock {
                kind: out_kind.to_string(),
                text,
                props: BTreeMap::new(),
                spans: Vec::new(),
            });
            *last_code = kind == "code";
            return;
        }

        // Todo checkbox prefix
        let trimmed_start = text.trim_start();
        let leading_ws = text.len() - trimmed_start.len();
        let first_char = trimmed_start.chars().next();
        if kind == "todo" || matches!(first_char, Some('☐' | '☑' | '☒')) {
            let mut checked = false;
            if let Some(ch) = first_char.filter(|c| matches!(c, '☐' | '☑' | '☒')) {
                checked = ch != '☐';
                let mut drop_len = leading_ws + ch.len_utf8();
                if trimmed_start[ch.len_utf8()..].starts_with(' ') {
                    drop_len += 1;
                }
                spans = drop_prefix(&spans, drop_len);
            }
            let left = child(p_pr, "w:ind")
                .and_then(|e| e.attr("w:left").or_else(|| e.attr("w:start")))
                .and_then(|s| s.parse::<f64>().ok());
            let level = numbered
                .as_ref()
                .map(|(_, ilvl)| *ilvl)
                .or_else(|| left.map(|l| (l / LIST_INDENT as f64).round() as i32 - 1))
                .unwrap_or(0)
                .clamp(0, 4);
            props.insert("indent".to_string(), level.to_string());
            props.insert(
                "checked".to_string(),
                if checked { "true" } else { "" }.to_string(),
            );
            let mut b = MdBlock::from_spans("todo", spans);
            b.props = props;
            blocks.push(b);
            return;
        }

        if kind == "callout" {
            if let Some(fill) = child(p_pr, "w:shd")
                .and_then(|e| e.attr("w:fill"))
                .and_then(|s| hex_color(Some(s)))
            {
                if let Some(idx) = CALLOUT_COLORS
                    .iter()
                    .position(|(bg, _)| bg[1..].eq_ignore_ascii_case(&fill))
                {
                    if idx > 0 {
                        props.insert("color".to_string(), idx.to_string());
                    }
                }
            }
            let emoji = icon.trim();
            if !emoji.is_empty() {
                props.insert("emoji".to_string(), emoji.to_string());
            }
            let mut b = MdBlock::from_spans("callout", spans);
            b.props = props;
            blocks.push(b);
            return;
        }

        if let Some((num_id, ilvl)) = numbered {
            if !kind.starts_with('h') {
                let fmt = self
                    .numbering
                    .get(&num_id)
                    .and_then(|lvls| lvls.get(&ilvl))
                    .map(String::as_str);
                let list_type = if kind == "bullet" || kind == "ordered" {
                    match fmt {
                        Some("bullet") => "bullet",
                        Some(_) => "ordered",
                        None => &kind,
                    }
                } else if fmt.is_none() || fmt == Some("bullet") {
                    "bullet"
                } else {
                    "ordered"
                };
                props.insert("indent".to_string(), ilvl.clamp(0, 4).to_string());
                let mut b = MdBlock::from_spans(list_type, spans);
                b.props = props;
                blocks.push(b);
                return;
            }
        }

        if kind == "bullet" || kind == "ordered" {
            props.insert("indent".to_string(), "0".to_string());
        }
        let mut b = MdBlock::from_spans(kind, spans);
        b.props = props;
        blocks.push(b);
    }

    fn table(&mut self, tbl: &XmlElement, blocks: &mut Vec<MdBlock>) {
        let mut rows: Vec<Vec<String>> = Vec::new();
        let mut merges: Vec<[usize; 4]> = Vec::new();
        let mut active: HashMap<usize, [usize; 4]> = HashMap::new();

        let table_pr = child(Some(tbl), "w:tblPr");
        let look = child(table_pr, "w:tblLook");
        let own_table =
            child(table_pr, "w:tblStyle").and_then(|e| e.attr("w:val")) == Some("OpenLarkTable");
        let header_col = own_table && look.and_then(|e| e.attr("w:firstColumn")) == Some("1");

        let mut row_els = Vec::new();
        fn collect_rows<'b>(node: &'b XmlElement, out: &mut Vec<&'b XmlElement>) {
            for el in node.child_elements() {
                if el.name == "w:tr" {
                    out.push(el);
                } else if matches!(el.name.as_str(), "w:sdt" | "w:sdtContent" | "w:customXml") {
                    collect_rows(el, out);
                }
            }
        }
        collect_rows(tbl, &mut row_els);
        if row_els.is_empty() {
            return;
        }
        let header_node = child(child(Some(row_els[0]), "w:trPr"), "w:tblHeader");
        let header = header_node.is_some_and(w_on);

        for (r_idx, tr) in row_els.iter().enumerate() {
            let mut row = Vec::new();
            let mut next_active: HashMap<usize, [usize; 4]> = HashMap::new();
            let mut cells = Vec::new();
            fn collect_cells<'b>(node: &'b XmlElement, out: &mut Vec<&'b XmlElement>) {
                for el in node.child_elements() {
                    if el.name == "w:tc" {
                        out.push(el);
                    } else if matches!(el.name.as_str(), "w:sdt" | "w:sdtContent" | "w:customXml") {
                        collect_cells(el, out);
                    }
                }
            }
            collect_cells(tr, &mut cells);

            for tc in cells {
                let tc_pr = child(Some(tc), "w:tcPr");
                let span = child(tc_pr, "w:gridSpan")
                    .and_then(|e| e.attr("w:val"))
                    .and_then(|v| v.parse::<usize>().ok())
                    .filter(|&s| (1..=64).contains(&s))
                    .unwrap_or(1);
                let v_merge = child(tc_pr, "w:vMerge");
                let v_val = v_merge.and_then(|e| e.attr("w:val"));
                let valid_v = v_merge.is_some()
                    && matches!(v_val, None | Some("restart" | "continue"));
                let continued = valid_v && v_val != Some("restart");
                let col_idx = row.len();

                let mut cell_lines = Vec::new();
                for p in children(Some(tc), Some("w:p")) {
                    let mut out = InlineOut {
                        spans: Vec::new(),
                        icon: String::new(),
                        has_unhandled_image: false,
                        images: Vec::new(),
                        text_boxes: Vec::new(),
                        comment_refs: Vec::new(),
                    };
                    self.inline(p, &mut out, None);
                    let txt: String = out.spans.iter().map(|s| s.text.as_str()).collect();
                    cell_lines.push(format!("{}{txt}", out.icon));
                }
                while cell_lines.len() > 1 && cell_lines.last().is_some_and(String::is_empty) {
                    cell_lines.pop();
                }
                let cell_text = cell_lines.join("\n");

                if continued {
                    if let Some(mut prior) = active.get(&col_idx).copied() {
                        if prior[3] == span && cell_text.is_empty() {
                            prior[2] += 1;
                            next_active.insert(col_idx, prior);
                        }
                    }
                } else if valid_v {
                    next_active.insert(col_idx, [r_idx, col_idx, 1, span]);
                } else if span > 1 {
                    merges.push([r_idx, col_idx, 1, span]);
                }

                row.push(cell_text);
                for _ in 1..span {
                    row.push(String::new());
                }
            }

            for (col, m) in &active {
                if next_active.get(col) != Some(m) && (m[2] > 1 || m[3] > 1) {
                    merges.push(*m);
                }
            }
            active = next_active;
            rows.push(row);
        }
        for m in active.values() {
            if m[2] > 1 || m[3] > 1 {
                merges.push(*m);
            }
        }

        let width = rows.iter().map(Vec::len).max().unwrap_or(0);
        if rows.is_empty() || width == 0 {
            return;
        }
        for r in &mut rows {
            r.resize(width, String::new());
        }
        let mut block = MdBlock::table(rows);
        if !header {
            block
                .props
                .insert("tableHeader".to_string(), "none".to_string());
        }
        if header_col {
            block
                .props
                .insert("tableHeaderColumn".to_string(), "column".to_string());
        }
        if !merges.is_empty() {
            if let Ok(json) = serde_json::to_string(&merges) {
                block.props.insert("tableMerges".to_string(), json);
            }
        }
        blocks.push(block);
    }

    fn walk_body(&mut self, node: &XmlElement, blocks: &mut Vec<MdBlock>, last_code: &mut bool) {
        for el in node.child_elements() {
            match el.name.as_str() {
                "w:p" => self.paragraph(el, blocks, last_code),
                "w:tbl" => {
                    *last_code = false;
                    self.table(el, blocks);
                }
                "w:sdt" => {
                    let inner = child(Some(el), "w:sdtContent").unwrap_or(el);
                    self.walk_body(inner, blocks, last_code);
                }
                "w:customXml" | "w:ins" | "w:moveTo" => self.walk_body(el, blocks, last_code),
                "mc:AlternateContent" => {
                    if let Some(branch) = select_alternate_branch(el) {
                        self.walk_body(branch, blocks, last_code);
                    }
                }
                _ => {}
            }
        }
    }
}

fn extract_hyperlink_instr(instr: &str) -> Option<&str> {
    let trimmed = instr.trim();
    let lower = trimmed.to_ascii_lowercase();
    let rest = lower.strip_prefix("hyperlink")?;
    if !rest.starts_with(char::is_whitespace) {
        return None;
    }
    let orig_rest = trimmed["hyperlink".len()..].trim_start();
    let after_quote = orig_rest.strip_prefix('"')?;
    let end = after_quote.find('"')?;
    Some(&after_quote[..end])
}

fn collect_textbox_contents(node: &XmlElement) -> Vec<String> {
    let mut out = Vec::new();
    fn walk(el: &XmlElement, out: &mut Vec<String>) {
        if el.name == "w:txbxContent" {
            let txt = extract_plain_xml_text(el, false);
            if !txt.is_empty() {
                out.push(txt);
            }
            return;
        }
        for c in el.child_elements() {
            walk(c, out);
        }
    }
    walk(node, &mut out);
    out
}

fn find_non_textbox_blip_rid(node: &XmlElement) -> Option<&str> {
    if node.name == "w:txbxContent" {
        return None;
    }
    if node.name == "a:blip" {
        return node.attr("r:embed");
    }
    for c in node.child_elements() {
        if let Some(rid) = find_non_textbox_blip_rid(c) {
            return Some(rid);
        }
    }
    None
}

fn find_first_el<'a>(node: &'a XmlElement, name: &str) -> Option<&'a XmlElement> {
    if node.name == name {
        return Some(node);
    }
    for c in node.child_elements() {
        if let Some(hit) = find_first_el(c, name) {
            return Some(hit);
        }
    }
    None
}

fn select_alternate_branch(node: &XmlElement) -> Option<&XmlElement> {
    fn has_useful(el: &XmlElement) -> bool {
        if matches!(
            el.name.as_str(),
            "w:txbxContent" | "a:blip" | "w:t" | "w:drawing" | "w:p" | "w:tbl"
        ) {
            return true;
        }
        el.child_elements().into_iter().any(has_useful)
    }
    if let Some(choice) = child(Some(node), "mc:Choice") {
        if has_useful(choice) {
            return Some(choice);
        }
    }
    if let Some(fallback) = child(Some(node), "mc:Fallback") {
        if has_useful(fallback) {
            return Some(fallback);
        }
    }
    None
}

fn drop_prefix(spans: &[MdSpan], mut skip: usize) -> Vec<MdSpan> {
    let mut out = Vec::new();
    for s in spans {
        if skip >= s.text.len() {
            skip -= s.text.len();
            continue;
        }
        out.push(MdSpan {
            text: s.text[skip..].to_string(),
            marks: s.marks.clone(),
        });
        skip = 0;
    }
    out
}

fn parse_rels_map(xml: Option<&XmlElement>) -> HashMap<String, (String, String, bool)> {
    let mut map = HashMap::new();
    for rel in children(xml, Some("Relationship")) {
        if let Some(id) = rel.attr("Id") {
            map.insert(
                id.to_string(),
                (
                    rel.attr("Type").unwrap_or("").to_string(),
                    rel.attr("Target").unwrap_or("").to_string(),
                    rel.attr("TargetMode") == Some("External"),
                ),
            );
        }
    }
    map
}

fn parse_notes_part(xml: Option<&XmlElement>, tag: &str) -> HashMap<String, String> {
    let mut map = HashMap::new();
    for el in children(xml, Some(tag)) {
        if matches!(
            el.attr("w:type"),
            Some("separator" | "continuationSeparator" | "continuationNotice")
        ) {
            continue;
        }
        if let Some(id) = el.attr("w:id").filter(|s| s.parse::<i32>().unwrap_or(0) > 0) {
            let text = extract_plain_xml_text(el, false);
            if !text.is_empty() {
                map.insert(id.to_string(), text);
            }
        }
    }
    map
}

fn parse_comments_part(xml: Option<&XmlElement>) -> HashMap<String, (String, Option<String>, String)> {
    let mut map = HashMap::new();
    for el in children(xml, Some("w:comment")) {
        let Some(id) = el.attr("w:id").filter(|s| !s.is_empty()) else {
            continue;
        };
        let text = extract_plain_xml_text(el, false);
        if text.is_empty() {
            continue;
        }
        let author = el.attr("w:author").unwrap_or("Word 批注").to_string();
        let date = el
            .attr("w:date")
            .filter(|s| !s.is_empty())
            .map(ToString::to_string);
        map.insert(id.to_string(), (author, date, text));
    }
    map
}

/// Parse `.docx` bytes into [`DocxImportResult`] with default options.
pub fn parse_docx(bytes: &[u8]) -> Result<DocxImportResult> {
    parse_docx_with_options(bytes, DocxImportOptions::default())
}

/// Parse `.docx` bytes into [`DocxImportResult`] with explicit options.
pub fn parse_docx_with_options(
    bytes: &[u8],
    options: DocxImportOptions,
) -> Result<DocxImportResult> {
    if bytes.len() > DOCX_MAX_BYTES {
        return Err(CodecError::Docx("DOCX file exceeds 10 MB limit".to_string()));
    }
    if bytes.len() >= 4 && bytes[0..4] == [0xd0, 0xcf, 0x11, 0xe0] {
        return Err(CodecError::Docx(
            "legacy .doc or encrypted OLE2 files are not supported".to_string(),
        ));
    }
    if bytes.len() < 4 || bytes[0] != 0x50 || bytes[1] != 0x4b {
        return Err(CodecError::Docx("invalid DOCX archive".to_string()));
    }

    let entries = list_zip(bytes)?;
    let by_name: HashMap<String, ZipEntry> = entries
        .into_iter()
        .map(|e| (e.name.trim_start_matches('/').to_string(), e))
        .collect();

    let read_xml = |name: &str| -> Result<Option<XmlElement>> {
        let Some(entry) = by_name.get(name) else {
            return Ok(None);
        };
        let data = read_zip_entry(bytes, entry, PART_LIMIT)?;
        let src = std::str::from_utf8(&data)?;
        let parsed = parse_xml_with_options(
            src,
            XmlParseOptions {
                max_nodes: 500_000,
                max_depth: 512,
            },
        )?;
        Ok(Some(canonicalize_namespaces(&parsed, docx_ns_map())?))
    };

    let mut main = "word/document.xml".to_string();
    let root_rels = parse_rels_map(read_xml("_rels/.rels")?.as_ref());
    for (rel_type, target, _) in root_rels.values() {
        if rel_type == REL_DOC || rel_type.ends_with("/officeDocument") {
            main = rel_target("", target);
        }
    }
    let document = read_xml(&main)?
        .ok_or_else(|| CodecError::Docx("missing word/document.xml".to_string()))?;
    if document.name != "w:document" {
        return Err(CodecError::Docx("invalid word/document.xml root".to_string()));
    }

    let (dir, file_name) = match main.rsplit_once('/') {
        Some((d, f)) => (format!("{d}/"), f),
        None => (String::new(), main.as_str()),
    };
    let doc_rels = parse_rels_map(read_xml(&format!("{dir}_rels/{file_name}.rels"))?.as_ref());

    let mut styles_path = format!("{dir}styles.xml");
    let mut numbering_path = format!("{dir}numbering.xml");
    let mut footnotes_path = format!("{dir}footnotes.xml");
    let mut endnotes_path = format!("{dir}endnotes.xml");
    let mut comments_path = format!("{dir}comments.xml");
    for (rel_type, target, _) in doc_rels.values() {
        if rel_type.ends_with("/styles") {
            styles_path = rel_target(&main, target);
        } else if rel_type.ends_with("/numbering") {
            numbering_path = rel_target(&main, target);
        } else if rel_type.ends_with("/footnotes") {
            footnotes_path = rel_target(&main, target);
        } else if rel_type.ends_with("/endnotes") {
            endnotes_path = rel_target(&main, target);
        } else if rel_type.ends_with("/comments") {
            comments_path = rel_target(&main, target);
        }
    }

    let mut images = BTreeMap::new();
    if options.load_images {
        let mut total = 0usize;
        for (id, (rel_type, target, external)) in &doc_rels {
            if *external || rel_type != &format!("{REL_BASE}/image") || images.len() >= 100 {
                continue;
            }
            let img_path = rel_target(&main, target);
            let Some(entry) = by_name.get(&img_path) else {
                continue;
            };
            if entry.size as usize > 10 * 1024 * 1024 || total + entry.size as usize > 30 * 1024 * 1024 {
                continue;
            }
            if let Ok(data) = read_zip_entry(bytes, entry, 10 * 1024 * 1024) {
                if let Some((ct, w, h)) = inspect_image_info(&data) {
                    if w > 0 && h > 0 && w <= 16384 && h <= 16384 {
                        total += data.len();
                        images.insert(
                            id.clone(),
                            DocxImage {
                                data,
                                content_type: ct,
                                width: w,
                                height: h,
                            },
                        );
                    }
                }
            }
        }
    }

    let body = child(Some(&document), "w:body");
    let body_width_emu = body.and_then(|b| {
        let sect = child(Some(b), "w:sectPr")?;
        let pg_sz = child(Some(sect), "w:pgSz")?;
        let pg_mar = child(Some(sect), "w:pgMar")?;
        let w: i64 = pg_sz.attr("w:w")?.parse().ok()?;
        let l: i64 = pg_mar.attr("w:left")?.parse().ok()?;
        let r: i64 = pg_mar.attr("w:right")?.parse().ok()?;
        let g: i64 = pg_mar.attr("w:gutter").unwrap_or("0").parse().ok()?;
        let twips = w - l - r - g;
        (twips > 0).then_some(twips * 635)
    });

    let styles = parse_styles(read_xml(&styles_path)?.as_ref());
    let numbering = parse_numbering(read_xml(&numbering_path)?.as_ref());
    let footnotes_map = parse_notes_part(read_xml(&footnotes_path)?.as_ref(), "w:footnote");
    let endnotes_map = parse_notes_part(read_xml(&endnotes_path)?.as_ref(), "w:endnote");
    let comments_map = parse_comments_part(read_xml(&comments_path)?.as_ref());

    let mut reader = DocxReader {
        styles,
        numbering,
        rels: doc_rels.clone(),
        images: &images,
        body_width_emu,
        footnotes_map,
        endnotes_map,
        comments_map,
        warnings: BTreeSet::new(),
        title: None,
        used_footnotes: Vec::new(),
        used_footnote_keys: HashMap::new(),
        active_comments: HashMap::new(),
        comment_quotes: HashMap::new(),
        comment_blocks: HashMap::new(),
        referenced_comments: Vec::new(),
        fields: Vec::new(),
    };

    let mut blocks = Vec::new();
    let mut last_code = false;
    if let Some(b) = body {
        reader.walk_body(b, &mut blocks, &mut last_code);
    }

    if !reader.used_footnotes.is_empty() {
        blocks.push(MdBlock::plain("divider", ""));
        blocks.push(MdBlock::plain("h4", "脚注与尾注"));
        for (i, fn_item) in reader.used_footnotes.iter().enumerate() {
            let prefix = if fn_item.kind == "footnote" {
                format!("[注{}] ", i + 1)
            } else {
                format!("[尾注{}] ", i + 1)
            };
            let mut bold_marks = BTreeMap::new();
            bold_marks.insert("bold".to_string(), "true".to_string());
            blocks.push(MdBlock::from_spans(
                "paragraph",
                vec![
                    MdSpan::with_marks(prefix, bold_marks),
                    MdSpan::plain(fn_item.text.clone()),
                ],
            ));
        }
    }

    let read_hf = |ref_tag: &str, prefix: &str| -> Result<Option<String>> {
        let sect_pr = child(body, "w:sectPr");
        let refs = children(sect_pr, Some(ref_tag));
        let chosen = refs
            .iter()
            .find(|r| r.attr("w:type").unwrap_or("default") == "default")
            .or_else(|| refs.first())
            .copied();
        let path = chosen
            .and_then(|r| r.attr("r:id"))
            .and_then(|rid| doc_rels.get(rid))
            .filter(|(_, _, ext)| !*ext)
            .map(|(_, target, _)| rel_target(&main, target))
            .or_else(|| {
                by_name
                    .keys()
                    .find(|n| n.starts_with(prefix) && n.ends_with(".xml"))
                    .cloned()
            });
        let Some(p) = path else {
            return Ok(None);
        };
        let Some(xml) = read_xml(&p)? else {
            return Ok(None);
        };
        let raw = extract_plain_xml_text(&xml, true);
        let cleaned = raw
            .replace("第 页 / 共 页", "")
            .replace("·", " ")
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ");
        Ok((!cleaned.is_empty()).then_some(cleaned))
    };

    let header_text = read_hf("w:headerReference", "word/header")?;
    let footer_text = read_hf("w:footerReference", "word/footer")?;

    let mut imported_comments = Vec::new();
    let mut seen_cids = HashSet::new();
    for cid in reader
        .referenced_comments
        .iter()
        .chain(reader.comments_map.keys())
    {
        if !seen_cids.insert(cid.clone()) {
            continue;
        }
        if let Some((author, date, text)) = reader.comments_map.get(cid) {
            imported_comments.push(DocxImportedComment {
                id: cid.clone(),
                author: author.clone(),
                date: date.clone(),
                text: text.clone(),
                quote: reader
                    .comment_quotes
                    .get(cid)
                    .map(|q| q.trim().to_string())
                    .filter(|q| !q.is_empty()),
                block_index: reader.comment_blocks.get(cid).copied(),
            });
        }
    }

    let title = reader.title;
    let warnings = reader.warnings.into_iter().collect();
    let footnotes = reader.used_footnotes;

    if blocks.is_empty() && title.is_none() {
        return Err(CodecError::Docx("document contains no importable blocks".to_string()));
    }

    Ok(DocxImportResult {
        blocks,
        title,
        warnings,
        images,
        comments: imported_comments,
        footnotes,
        header_text,
        footer_text,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::markdown::parse_markdown;

    #[test]
    fn docx_roundtrip_blocks_tables_inline_marks_and_comments() {
        let blocks = parse_markdown(
            "\
# Section 1

Paragraph with **bold**, *italic*, <u>underline</u>, ~~strike~~, `code`, and [link](https://example.com).

- Bullet A
1. Ordered 1
- [x] Done task
- [ ] Open task
> [!CALLOUT emoji=💡 color=1] Important callout
> Normal quote

```rust
let x = 1;
```

---

| Name | Score |
| --- | --- |
| Alice | 100 |
",
        );

        let opts = DocxExportOptions {
            title: Some("Doc Title".to_string()),
            header_text: Some("Confidential".to_string()),
            footer_text: Some("OpenLark".to_string()),
            include_page_numbers: true,
            comments: vec![DocxExportComment {
                author: "Reviewer".to_string(),
                date: Some("2026-01-02T00:00:00Z".to_string()),
                body: "Looks good!".to_string(),
                block_index: Some(1),
                resolved: false,
            }],
            ..Default::default()
        };

        let bytes = build_docx_with_options(&blocks, &opts).unwrap();
        let parsed = parse_docx(&bytes).unwrap();
        assert_eq!(parsed.title.as_deref(), Some("Doc Title"));
        assert_eq!(parsed.header_text.as_deref(), Some("Confidential"));
        assert_eq!(parsed.footer_text.as_deref(), Some("OpenLark"));
        assert_eq!(parsed.comments.len(), 1);
        assert_eq!(parsed.comments[0].text, "Looks good!");

        assert!(parsed.blocks.iter().any(|b| b.kind == "h1" && b.text == "Section 1"));
        assert!(parsed.blocks.iter().any(|b| b.kind == "bullet" && b.text == "Bullet A"));
        assert!(parsed.blocks.iter().any(|b| b.kind == "ordered" && b.text == "Ordered 1"));
        assert!(parsed.blocks.iter().any(|b| b.kind == "todo" && b.props.get("checked").map(String::as_str) == Some("true")));
        assert!(parsed.blocks.iter().any(|b| b.kind == "callout" && b.props.get("emoji").map(String::as_str) == Some("💡")));
        assert!(parsed.blocks.iter().any(|b| b.kind == "quote" && b.text == "Normal quote"));
        assert!(parsed.blocks.iter().any(|b| b.kind == "code" && b.text == "let x = 1;"));
        assert!(parsed.blocks.iter().any(|b| b.kind == "divider"));
        assert!(parsed.blocks.iter().any(|b| b.kind == "table"));

        let para = parsed.blocks.iter().find(|b| b.kind == "paragraph").unwrap();
        assert!(para.spans.iter().any(|s| s.is_bold()));
        assert!(para.spans.iter().any(|s| s.is_italic()));
        assert!(para.spans.iter().any(|s| s.is_underline()));
        assert!(para.spans.iter().any(|s| s.is_strike()));
        assert!(para.spans.iter().any(|s| s.is_code()));
        assert!(para.spans.iter().any(|s| s.link() == Some("https://example.com")));
    }

    #[test]
    fn rejects_ole2_doc_and_corrupt_files() {
        assert!(parse_docx(&[0xd0, 0xcf, 0x11, 0xe0, 0x00]).is_err());
        assert!(parse_docx(b"not a zip").is_err());
    }
}
