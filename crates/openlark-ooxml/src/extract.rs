//! Attachment plain-text extractor for full-text search indexing.
//!
//! Supports DOCX, XLSX, PPTX, HTML, Markdown/JSON/code/plain-text, and basic
//! PDF literal/hex text stream extraction (including `/FlateDecode`).
//! Extracted text is normalized and capped at 256 KiB on a valid UTF-8 boundary.

use std::cmp::Ordering;
use std::collections::HashMap;
use std::io::Read;

use flate2::read::ZlibDecoder;

use crate::markdown::decode_html_entities;
use crate::xml::{parse_xml_with_options, XmlElement, XmlNode, XmlParseOptions};
use crate::zip::{list_zip, read_zip_entry, ZipEntry};

pub const MAX_EXTRACTED_ATTACHMENT_BYTES: usize = 256 * 1024;
const MAX_ZIP_ENTRY_BYTES: usize = 16 * 1024 * 1024;
const MAX_PDF_STREAM_BYTES: usize = 8 * 1024 * 1024;

/// Extract searchable plain text from an attachment (`<= 256 KiB` UTF-8 safe).
/// Returns `None` for unsupported binary formats or empty extracted text.
pub fn extract_text_for_index(
    filename: &str,
    content_type: &str,
    bytes: &[u8],
) -> Option<String> {
    if bytes.is_empty() {
        return None;
    }

    let ext = filename
        .trim()
        .rsplit_once('.')
        .map(|(_, e)| format!(".{}", e.to_ascii_lowercase()))
        .unwrap_or_default();
    let media_type = content_type
        .split(';')
        .next()
        .unwrap_or("")
        .trim()
        .to_ascii_lowercase();

    let raw_text = if ext == ".docx" || media_type.contains("wordprocessingml") {
        extract_docx_text(bytes)
    } else if ext == ".xlsx" || media_type.contains("spreadsheetml") {
        extract_xlsx_text(bytes)
    } else if ext == ".pptx" || media_type.contains("presentationml") {
        extract_pptx_text(bytes)
    } else if ext == ".pdf"
        || media_type == "application/pdf"
        || trim_ascii_start(bytes).starts_with(b"%PDF-")
    {
        extract_pdf_text(bytes)
    } else if bytes.len() >= 4 && bytes[0..4] == [b'P', b'K', 3, 4] {
        match sniff_ooxml_kind(bytes) {
            Some("docx") => extract_docx_text(bytes),
            Some("xlsx") => extract_xlsx_text(bytes),
            Some("pptx") => extract_pptx_text(bytes),
            _ => String::new(),
        }
    } else if is_plain_text_attachment(&ext, &media_type) {
        let is_html = ext == ".html" || ext == ".htm" || media_type == "text/html";
        extract_plain_text(bytes, is_html)
    } else {
        String::new()
    };

    let finalized = finalize_extracted_text(&raw_text);
    if finalized.is_empty() {
        None
    } else {
        Some(finalized)
    }
}

fn trim_ascii_start(mut b: &[u8]) -> &[u8] {
    while let Some(&first) = b.first() {
        if matches!(first, b' ' | b'\t' | b'\r' | b'\n') {
            b = &b[1..];
        } else {
            break;
        }
    }
    b
}

fn is_plain_text_attachment(ext: &str, media_type: &str) -> bool {
    if matches!(
        ext,
        ".txt"
            | ".md"
            | ".markdown"
            | ".csv"
            | ".tsv"
            | ".json"
            | ".yaml"
            | ".yml"
            | ".html"
            | ".htm"
            | ".xml"
            | ".go"
            | ".ts"
            | ".tsx"
            | ".js"
            | ".jsx"
            | ".mjs"
            | ".cjs"
            | ".py"
            | ".sql"
            | ".css"
            | ".scss"
            | ".less"
            | ".sh"
            | ".bash"
            | ".zsh"
            | ".toml"
            | ".ini"
            | ".cfg"
            | ".conf"
            | ".log"
            | ".java"
            | ".rs"
            | ".c"
            | ".h"
            | ".cpp"
            | ".hpp"
            | ".rb"
            | ".php"
            | ".swift"
            | ".kt"
            | ".vue"
            | ".svelte"
    ) {
        return true;
    }
    if media_type.starts_with("text/") {
        return true;
    }
    matches!(
        media_type,
        "application/json"
            | "application/xml"
            | "application/javascript"
            | "application/x-javascript"
            | "application/x-yaml"
            | "application/yaml"
            | "application/sql"
            | "application/csv"
    )
}

fn finalize_extracted_text(raw: &str) -> String {
    if raw.is_empty() {
        return String::new();
    }
    let cleaned = raw.replace('\0', "").replace("\r\n", "\n").replace('\r', "\n");
    let mut out = String::with_capacity(cleaned.len().min(MAX_EXTRACTED_ATTACHMENT_BYTES));
    for line in cleaned.split('\n') {
        let mut line_clean = String::new();
        for word in line.split_whitespace() {
            if !line_clean.is_empty() {
                line_clean.push(' ');
            }
            line_clean.push_str(word);
        }
        if line_clean.is_empty() {
            continue;
        }
        if !out.is_empty() {
            out.push('\n');
        }
        out.push_str(&line_clean);
        if out.len() >= MAX_EXTRACTED_ATTACHMENT_BYTES {
            break;
        }
    }
    truncate_utf8(&out, MAX_EXTRACTED_ATTACHMENT_BYTES).to_string()
}

fn truncate_utf8(s: &str, max_bytes: usize) -> &str {
    if s.len() <= max_bytes {
        return s;
    }
    let mut cut = max_bytes;
    while cut > 0 && !s.is_char_boundary(cut) {
        cut -= 1;
    }
    &s[..cut]
}

fn decode_utf16(bytes: &[u8], big_endian: bool) -> String {
    let units: Vec<u16> = bytes
        .chunks_exact(2)
        .map(|c| {
            if big_endian {
                u16::from_be_bytes([c[0], c[1]])
            } else {
                u16::from_le_bytes([c[0], c[1]])
            }
        })
        .collect();
    String::from_utf16_lossy(&units)
}

fn extract_plain_text(data: &[u8], is_html: bool) -> String {
    let mut text = if data.len() >= 2 && data[0] == 0xfe && data[1] == 0xff {
        decode_utf16(&data[2..], true)
    } else if data.len() >= 2 && data[0] == 0xff && data[1] == 0xfe {
        decode_utf16(&data[2..], false)
    } else {
        let check_len = data.len().min(4096);
        if data[..check_len].contains(&0) {
            return String::new();
        }
        let trimmed = data.strip_prefix(&[0xef, 0xbb, 0xbf]).unwrap_or(data);
        let max_in = (MAX_EXTRACTED_ATTACHMENT_BYTES * 2).min(trimmed.len());
        String::from_utf8_lossy(truncate_bytes_slice(trimmed, max_in)).into_owned()
    };

    if is_html {
        text = strip_html_for_index(&text);
    }
    text
}

fn truncate_bytes_slice(b: &[u8], max: usize) -> &[u8] {
    if b.len() <= max {
        return b;
    }
    // Avoid cutting in the middle of a multi-byte UTF-8 sequence when possible
    let mut end = max;
    while end > 0 && (b[end] & 0xc0) == 0x80 && max - end < 4 {
        end -= 1;
    }
    &b[..end]
}

fn strip_html_for_index(input: &str) -> String {
    let mut s = strip_tag_block_ci(input, "<script", "</script>");
    s = strip_tag_block_ci(&s, "<style", "</style>");
    // Strip comments
    while let Some(start) = s.find("<!--") {
        if let Some(end_rel) = s[start + 4..].find("-->") {
            s.replace_range(start..start + 4 + end_rel + 3, " ");
        } else {
            s.truncate(start);
            break;
        }
    }

    let mut out = String::with_capacity(s.len());
    let mut pos = 0;
    while pos < s.len() {
        let Some(lt_rel) = s[pos..].find('<') else {
            out.push_str(&s[pos..]);
            break;
        };
        out.push_str(&s[pos..pos + lt_rel]);
        let tag_start = pos + lt_rel;
        let Some(gt_rel) = s[tag_start..].find('>') else {
            break;
        };
        let tag_inner = s[tag_start + 1..tag_start + gt_rel].trim();
        let name = tag_inner
            .trim_start_matches('/')
            .split(|c: char| c.is_whitespace() || c == '/')
            .next()
            .unwrap_or("")
            .to_ascii_lowercase();
        let is_block = matches!(
            name.as_str(),
            "p" | "div"
                | "br"
                | "li"
                | "tr"
                | "td"
                | "th"
                | "h1"
                | "h2"
                | "h3"
                | "h4"
                | "h5"
                | "h6"
                | "section"
                | "article"
                | "blockquote"
                | "pre"
                | "header"
                | "footer"
                | "hr"
        );
        out.push(if is_block { '\n' } else { ' ' });
        pos = tag_start + gt_rel + 1;
    }
    decode_html_entities(&out)
}

fn strip_tag_block_ci(input: &str, open: &str, close: &str) -> String {
    let mut s = input.to_string();
    loop {
        let lower = s.to_ascii_lowercase();
        let Some(start) = lower.find(open) else {
            break;
        };
        let after = start + open.len();
        if let Some(end_rel) = lower[after..].find(close) {
            s.replace_range(start..after + end_rel + close.len(), " ");
        } else {
            s.truncate(start);
            break;
        }
    }
    s
}

fn sniff_ooxml_kind(data: &[u8]) -> Option<&'static str> {
    let entries = list_zip(data).ok()?;
    for entry in &entries {
        let lower = entry.name.to_ascii_lowercase();
        if lower == "word/document.xml" {
            return Some("docx");
        }
        if lower == "xl/workbook.xml"
            || lower == "xl/sharedstrings.xml"
            || lower.starts_with("xl/worksheets/sheet")
        {
            return Some("xlsx");
        }
        if lower == "ppt/presentation.xml" || lower.starts_with("ppt/slides/slide") {
            return Some("pptx");
        }
    }
    None
}

fn natural_cmp(a: &str, b: &str) -> Ordering {
    let first_num = |s: &str| -> Option<u64> {
        let start = s.find(|c: char| c.is_ascii_digit())?;
        let end = start
            + s[start..]
                .bytes()
                .take_while(|b| b.is_ascii_digit())
                .count();
        s[start..end].parse::<u64>().ok()
    };
    match (first_num(a), first_num(b)) {
        (Some(na), Some(nb)) if na != nb => na.cmp(&nb),
        _ => a.cmp(b),
    }
}

fn local_name(name: &str) -> &str {
    name.rsplit_once(':').map(|(_, l)| l).unwrap_or(name)
}

fn parse_zip_xml(bytes: &[u8], entry: &ZipEntry) -> Option<XmlElement> {
    let raw = read_zip_entry(bytes, entry, MAX_ZIP_ENTRY_BYTES).ok()?;
    let src = std::str::from_utf8(&raw).ok()?;
    parse_xml_with_options(
        src,
        XmlParseOptions {
            max_nodes: 500_000,
            max_depth: 512,
        },
    )
    .ok()
}

fn extract_word_or_drawing_paragraphs(root: &XmlElement) -> String {
    let mut out = String::new();
    let mut para = String::new();

    let flush = |para: &mut String, out: &mut String| {
        if para.is_empty() {
            return;
        }
        if !out.is_empty() {
            out.push('\n');
        }
        out.push_str(para);
        para.clear();
    };

    fn walk(
        el: &XmlElement,
        para: &mut String,
        out: &mut String,
        flush: &dyn Fn(&mut String, &mut String),
    ) {
        if out.len() >= MAX_EXTRACTED_ATTACHMENT_BYTES {
            return;
        }
        match local_name(&el.name) {
            "p" => {
                flush(para, out);
                for c in &el.children {
                    if let XmlNode::Element(sub) = c {
                        walk(sub, para, out, flush);
                    }
                }
                flush(para, out);
            }
            "t" => {
                for c in &el.children {
                    if let XmlNode::Text(t) = c {
                        para.push_str(t);
                    }
                }
            }
            "tab" => para.push('\t'),
            "br" | "cr" => para.push('\n'),
            _ => {
                for c in &el.children {
                    if let XmlNode::Element(sub) = c {
                        walk(sub, para, out, flush);
                    }
                }
            }
        }
    }

    walk(root, &mut para, &mut out, &flush);
    flush(&mut para, &mut out);
    out
}

fn extract_docx_text(bytes: &[u8]) -> String {
    let Ok(entries) = list_zip(bytes) else {
        return String::new();
    };
    let mut primary: Option<&ZipEntry> = None;
    let mut extras: Vec<&ZipEntry> = Vec::new();
    for entry in &entries {
        let lower = entry.name.to_ascii_lowercase();
        if lower == "word/document.xml" {
            primary = Some(entry);
        } else if (lower.starts_with("word/header")
            || lower.starts_with("word/footer")
            || lower == "word/footnotes.xml"
            || lower == "word/endnotes.xml")
            && lower.ends_with(".xml")
        {
            extras.push(entry);
        }
    }
    extras.sort_by(|a, b| natural_cmp(&a.name, &b.name));

    let mut files = Vec::with_capacity(1 + extras.len());
    if let Some(p) = primary {
        files.push(p);
    }
    files.extend(extras);

    let mut out = String::new();
    for f in files {
        if out.len() >= MAX_EXTRACTED_ATTACHMENT_BYTES {
            break;
        }
        if let Some(xml) = parse_zip_xml(bytes, f) {
            let part = extract_word_or_drawing_paragraphs(&xml);
            if !part.is_empty() {
                if !out.is_empty() {
                    out.push('\n');
                }
                out.push_str(&part);
            }
        }
    }
    out
}

fn extract_xlsx_text(bytes: &[u8]) -> String {
    let Ok(entries) = list_zip(bytes) else {
        return String::new();
    };
    let mut shared_entry: Option<&ZipEntry> = None;
    let mut sheet_entries: Vec<&ZipEntry> = Vec::new();
    for entry in &entries {
        let lower = entry.name.to_ascii_lowercase();
        if lower == "xl/sharedstrings.xml" {
            shared_entry = Some(entry);
        } else if lower.starts_with("xl/worksheets/sheet") && lower.ends_with(".xml") {
            sheet_entries.push(entry);
        }
    }
    sheet_entries.sort_by(|a, b| natural_cmp(&a.name, &b.name));

    let shared: Vec<String> = shared_entry
        .and_then(|e| parse_zip_xml(bytes, e))
        .map(|root| {
            let mut list = Vec::new();
            for c in root.child_elements() {
                if local_name(&c.name) == "si" {
                    let mut buf = String::new();
                    fn collect_si(el: &XmlElement, buf: &mut String) {
                        if local_name(&el.name) == "rPh" {
                            return;
                        }
                        if local_name(&el.name) == "t" {
                            for n in &el.children {
                                if let XmlNode::Text(t) = n {
                                    buf.push_str(t);
                                }
                            }
                            return;
                        }
                        for n in &el.children {
                            if let XmlNode::Element(sub) = n {
                                collect_si(sub, buf);
                            }
                        }
                    }
                    collect_si(c, &mut buf);
                    list.push(buf);
                }
            }
            list
        })
        .unwrap_or_default();

    let mut out = String::new();
    for entry in sheet_entries {
        if out.len() >= MAX_EXTRACTED_ATTACHMENT_BYTES {
            break;
        }
        let Some(ws) = parse_zip_xml(bytes, entry) else {
            continue;
        };
        let Some(sheet_data) = ws
            .child_elements()
            .into_iter()
            .find(|el| local_name(&el.name) == "sheetData")
        else {
            continue;
        };
        for row in sheet_data.child_elements() {
            if local_name(&row.name) != "row" {
                continue;
            }
            let mut row_cells = Vec::new();
            for cell in row.child_elements() {
                if local_name(&cell.name) != "c" {
                    continue;
                }
                let cell_type = cell.attr("t").unwrap_or("");
                let mut v_text = String::new();
                let mut is_text = String::new();
                for sub in cell.child_elements() {
                    match local_name(&sub.name) {
                        "v" => v_text.push_str(&sub.text_content()),
                        "is" => {
                            fn collect_is(el: &XmlElement, buf: &mut String) {
                                if local_name(&el.name) == "t" {
                                    buf.push_str(&el.text_content());
                                    return;
                                }
                                for sub in el.child_elements() {
                                    collect_is(sub, buf);
                                }
                            }
                            collect_is(sub, &mut is_text);
                        }
                        _ => {}
                    }
                }
                let val = match cell_type {
                    "s" => v_text
                        .trim()
                        .parse::<usize>()
                        .ok()
                        .and_then(|idx| shared.get(idx))
                        .cloned()
                        .unwrap_or_default(),
                    "inlineStr" => is_text,
                    "b" => match v_text.trim() {
                        "1" => "TRUE".to_string(),
                        "0" => "FALSE".to_string(),
                        _ => String::new(),
                    },
                    _ => v_text,
                };
                let trimmed = val.trim();
                if !trimmed.is_empty() {
                    row_cells.push(trimmed.to_string());
                }
            }
            if !row_cells.is_empty() {
                if !out.is_empty() {
                    out.push('\n');
                }
                out.push_str(&row_cells.join(" "));
            }
            if out.len() >= MAX_EXTRACTED_ATTACHMENT_BYTES {
                break;
            }
        }
    }

    if out.is_empty() && !shared.is_empty() {
        return shared.join("\n");
    }
    out
}

fn extract_pptx_text(bytes: &[u8]) -> String {
    let Ok(entries) = list_zip(bytes) else {
        return String::new();
    };
    let by_name: HashMap<String, &ZipEntry> = entries
        .iter()
        .map(|e| (e.name.to_ascii_lowercase(), e))
        .collect();
    let _ = by_name;
    let mut slides: Vec<&ZipEntry> = Vec::new();
    let mut notes: Vec<&ZipEntry> = Vec::new();
    for entry in &entries {
        let lower = entry.name.to_ascii_lowercase();
        if lower.starts_with("ppt/slides/slide") && lower.ends_with(".xml") {
            slides.push(entry);
        } else if lower.starts_with("ppt/notesslides/notesslide") && lower.ends_with(".xml") {
            notes.push(entry);
        }
    }
    slides.sort_by(|a, b| natural_cmp(&a.name, &b.name));
    notes.sort_by(|a, b| natural_cmp(&a.name, &b.name));

    let mut out = String::new();
    for entry in slides.into_iter().chain(notes) {
        if out.len() >= MAX_EXTRACTED_ATTACHMENT_BYTES {
            break;
        }
        if let Some(xml) = parse_zip_xml(bytes, entry) {
            let part = extract_word_or_drawing_paragraphs(&xml);
            if !part.is_empty() {
                if !out.is_empty() {
                    out.push('\n');
                }
                out.push_str(&part);
            }
        }
    }
    out
}

// ---------- PDF literal/hex text stream extraction ----------

fn find_bytes(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    haystack
        .windows(needle.len())
        .position(|w| w == needle)
}

fn rfind_bytes(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    haystack
        .windows(needle.len())
        .rposition(|w| w == needle)
}

fn is_pdf_delim_or_space(b: u8) -> bool {
    matches!(
        b,
        b' ' | b'\t' | b'\r' | b'\n' | 0x0c | 0 | b'>' | b']' | b')' | b'/' | b'%'
    )
}

fn last_pdf_dict(slice: &[u8]) -> &[u8] {
    match rfind_bytes(slice, b"<<") {
        Some(pos) => &slice[pos..],
        None => slice,
    }
}

fn has_pdf_flate_filter(dict_ctx: &[u8]) -> bool {
    let dict = last_pdf_dict(dict_ctx);
    find_bytes(dict, b"/FlateDecode").is_some()
        || find_bytes(dict, b"/Fl ").is_some()
        || find_bytes(dict, b"/Fl\n").is_some()
        || find_bytes(dict, b"/Fl\r").is_some()
        || find_bytes(dict, b"/Fl]").is_some()
        || find_bytes(dict, b"/Fl>").is_some()
}

fn has_pdf_image_filter(dict_ctx: &[u8]) -> bool {
    let dict = last_pdf_dict(dict_ctx);
    [
        b"/DCTDecode".as_slice(),
        b"/JPXDecode".as_slice(),
        b"/JBIG2Decode".as_slice(),
        b"/CCITTFaxDecode".as_slice(),
    ]
    .iter()
    .any(|tok| find_bytes(dict, tok).is_some())
}

fn inflate_pdf_stream(raw: &[u8]) -> Option<Vec<u8>> {
    let try_inflate = |input: &[u8]| -> Option<Vec<u8>> {
        let dec = ZlibDecoder::new(input);
        let mut bounded = dec.take(MAX_PDF_STREAM_BYTES as u64);
        let mut out = Vec::new();
        let res = bounded.read_to_end(&mut out);
        if (res.is_ok() || !out.is_empty()) && !out.is_empty() {
            Some(out)
        } else {
            None
        }
    };
    if let Some(out) = try_inflate(raw) {
        return Some(out);
    }
    let trimmed = raw
        .iter()
        .position(|&b| b != b'\r' && b != b'\n')
        .map(|i| &raw[i..])
        .unwrap_or(&[]);
    if trimmed.len() < raw.len() {
        return try_inflate(trimmed);
    }
    None
}

enum PdfToken {
    Op(String),
    Str(String),
    Num(f64),
    Array(Vec<PdfToken>),
}

fn is_pdf_token_break(c: u8) -> bool {
    matches!(
        c,
        b' ' | b'\t'
            | b'\r'
            | b'\n'
            | 0x0c
            | 0
            | b'('
            | b')'
            | b'<'
            | b'>'
            | b'['
            | b']'
            | b'{'
            | b'}'
            | b'/'
            | b'%'
    )
}

fn decode_pdf_string_bytes(raw: &[u8]) -> String {
    if raw.is_empty() {
        return String::new();
    }
    if raw.len() >= 2 && raw[0] == 0xfe && raw[1] == 0xff {
        return decode_utf16(&raw[2..], true);
    }
    if raw.len() >= 2 && raw[0] == 0xff && raw[1] == 0xfe {
        return decode_utf16(&raw[2..], false);
    }
    if let Ok(s) = std::str::from_utf8(raw) {
        return s.to_string();
    }
    raw.iter().map(|&b| b as char).collect()
}

fn read_pdf_literal_string(b: &[u8], idx: &mut usize) -> String {
    let mut raw = Vec::new();
    let mut depth = 1usize;
    let mut i = *idx;
    while i < b.len() && depth > 0 {
        let c = b[i];
        i += 1;
        if c == b'\\' {
            if i >= b.len() {
                break;
            }
            let esc = b[i];
            i += 1;
            match esc {
                b'n' => raw.push(b'\n'),
                b'r' => raw.push(b'\r'),
                b't' => raw.push(b'\t'),
                b'b' => raw.push(0x08),
                b'f' => raw.push(0x0c),
                b'(' | b')' | b'\\' => raw.push(esc),
                b'\r' => {
                    if i < b.len() && b[i] == b'\n' {
                        i += 1;
                    }
                }
                b'\n' => {}
                b'0'..=b'7' => {
                    let mut val = (esc - b'0') as u16;
                    for _ in 0..2 {
                        if i < b.len() && (b'0'..=b'7').contains(&b[i]) {
                            val = val * 8 + (b[i] - b'0') as u16;
                            i += 1;
                        } else {
                            break;
                        }
                    }
                    raw.push((val & 0xff) as u8);
                }
                other => raw.push(other),
            }
            continue;
        }
        if c == b'(' {
            depth += 1;
            raw.push(c);
        } else if c == b')' {
            depth -= 1;
            if depth > 0 {
                raw.push(c);
            }
        } else {
            raw.push(c);
        }
    }
    *idx = i;
    decode_pdf_string_bytes(&raw)
}

fn read_pdf_hex_string(b: &[u8], idx: &mut usize) -> String {
    let mut hex = Vec::new();
    let mut i = *idx;
    while i < b.len() {
        let c = b[i];
        i += 1;
        if c == b'>' {
            break;
        }
        if c.is_ascii_hexdigit() {
            hex.push(c);
        }
    }
    *idx = i;
    if hex.is_empty() {
        return String::new();
    }
    if hex.len() % 2 == 1 {
        hex.push(b'0');
    }
    let hex_val = |c: u8| -> u8 {
        match c {
            b'0'..=b'9' => c - b'0',
            b'a'..=b'f' => c - b'a' + 10,
            b'A'..=b'F' => c - b'A' + 10,
            _ => 0,
        }
    };
    let raw: Vec<u8> = hex
        .chunks_exact(2)
        .map(|pair| (hex_val(pair[0]) << 4) | hex_val(pair[1]))
        .collect();
    decode_pdf_string_bytes(&raw)
}

fn tokenize_pdf_stream(b: &[u8]) -> Vec<PdfToken> {
    let mut tokens = Vec::new();
    let mut i = 0usize;

    let skip_ws_comments = |b: &[u8], i: &mut usize| {
        while *i < b.len() {
            let c = b[*i];
            if matches!(c, b' ' | b'\t' | b'\r' | b'\n' | 0x0c | 0) {
                *i += 1;
            } else if c == b'%' {
                while *i < b.len() && b[*i] != b'\n' && b[*i] != b'\r' {
                    *i += 1;
                }
            } else {
                break;
            }
        }
    };

    fn read_token(
        b: &[u8],
        i: &mut usize,
        skip_ws: &dyn Fn(&[u8], &mut usize),
        depth: usize,
    ) -> Option<PdfToken> {
        skip_ws(b, i);
        if *i >= b.len() {
            return None;
        }
        let c = b[*i];
        match c {
            b'(' => {
                *i += 1;
                Some(PdfToken::Str(read_pdf_literal_string(b, i)))
            }
            b'<' => {
                if b.get(*i + 1) == Some(&b'<') {
                    *i += 2;
                    Some(PdfToken::Op("<<".to_string()))
                } else {
                    *i += 1;
                    Some(PdfToken::Str(read_pdf_hex_string(b, i)))
                }
            }
            b'>' => {
                if b.get(*i + 1) == Some(&b'>') {
                    *i += 2;
                    Some(PdfToken::Op(">>".to_string()))
                } else {
                    *i += 1;
                    Some(PdfToken::Op(">".to_string()))
                }
            }
            b'[' => {
                *i += 1;
                let mut items = Vec::new();
                if depth < 16 {
                    while *i < b.len() {
                        skip_ws(b, i);
                        if *i >= b.len() {
                            break;
                        }
                        if b[*i] == b']' {
                            *i += 1;
                            break;
                        }
                        let Some(sub) = read_token(b, i, skip_ws, depth + 1) else {
                            break;
                        };
                        items.push(sub);
                    }
                }
                Some(PdfToken::Array(items))
            }
            b']' => {
                *i += 1;
                Some(PdfToken::Op("]".to_string()))
            }
            b'{' | b'}' => {
                *i += 1;
                Some(PdfToken::Op((c as char).to_string()))
            }
            b'/' => {
                let start = *i;
                *i += 1;
                while *i < b.len() && !is_pdf_token_break(b[*i]) {
                    *i += 1;
                }
                Some(PdfToken::Str(
                    String::from_utf8_lossy(&b[start..*i]).into_owned(),
                ))
            }
            _ => {
                let start = *i;
                while *i < b.len() && !is_pdf_token_break(b[*i]) {
                    *i += 1;
                }
                if *i == start {
                    *i += 1;
                }
                let word = String::from_utf8_lossy(&b[start..*i]).into_owned();
                if let Ok(num) = word.parse::<f64>() {
                    Some(PdfToken::Num(num))
                } else {
                    Some(PdfToken::Op(word))
                }
            }
        }
    }

    while i < b.len() {
        let Some(tok) = read_token(b, &mut i, &skip_ws_comments, 0) else {
            break;
        };
        tokens.push(tok);
    }
    tokens
}

fn parse_pdf_content_stream(stream: &[u8]) -> String {
    let tokens = tokenize_pdf_stream(stream);
    let mut out = String::new();
    let mut operands: Vec<PdfToken> = Vec::new();
    let mut in_bt = false;

    let append_sep = |out: &mut String, sep: char| {
        let Some(last) = out.chars().last() else {
            return;
        };
        if sep == '\n' {
            if last != '\n' {
                out.push('\n');
            }
        } else if !matches!(last, ' ' | '\n' | '\t') {
            out.push(sep);
        }
    };

    for tok in tokens {
        match tok {
            PdfToken::Op(op) => {
                match op.as_str() {
                    "BT" => in_bt = true,
                    "ET" => {
                        if in_bt {
                            append_sep(&mut out, '\n');
                        }
                        in_bt = false;
                    }
                    "Tj" => {
                        if in_bt {
                            if let Some(PdfToken::Str(s)) = operands.last() {
                                out.push_str(s);
                            }
                        }
                    }
                    "TJ" => {
                        if in_bt {
                            if let Some(PdfToken::Array(items)) = operands.last() {
                                for item in items {
                                    match item {
                                        PdfToken::Str(s) => out.push_str(s),
                                        PdfToken::Num(n) if *n <= -150.0 => {
                                            append_sep(&mut out, ' ');
                                        }
                                        _ => {}
                                    }
                                }
                            }
                        }
                    }
                    "'" | "\"" => {
                        if in_bt {
                            if let Some(PdfToken::Str(s)) = operands.last() {
                                append_sep(&mut out, '\n');
                                out.push_str(s);
                            }
                        }
                    }
                    "T*" => {
                        if in_bt {
                            append_sep(&mut out, '\n');
                        }
                    }
                    "Td" | "TD" => {
                        if in_bt {
                            let has_y_shift = operands.len() >= 2
                                && matches!(operands.last(), Some(PdfToken::Num(n)) if *n != 0.0);
                            append_sep(&mut out, if has_y_shift { '\n' } else { ' ' });
                        }
                    }
                    "Tm" => {
                        if in_bt {
                            append_sep(&mut out, ' ');
                        }
                    }
                    _ => {}
                }
                operands.clear();
                if out.len() >= MAX_EXTRACTED_ATTACHMENT_BYTES {
                    break;
                }
            }
            other => operands.push(other),
        }
    }
    out
}

fn extract_pdf_text(data: &[u8]) -> String {
    let mut out = String::new();
    let mut stream_count = 0usize;
    let mut pos = 0usize;

    while pos < data.len() && out.len() < MAX_EXTRACTED_ATTACHMENT_BYTES {
        let Some(rel) = find_bytes(&data[pos..], b"stream") else {
            break;
        };
        let kw_pos = pos + rel;
        if kw_pos > 0 && !is_pdf_delim_or_space(data[kw_pos - 1]) {
            pos = kw_pos + 6;
            continue;
        }
        let mut body_start = kw_pos + 6;
        if body_start >= data.len() {
            break;
        }
        if data[body_start] == b'\r' && data.get(body_start + 1) == Some(&b'\n') {
            body_start += 2;
        } else if matches!(data[body_start], b'\n' | b'\r') {
            body_start += 1;
        } else {
            pos = body_start;
            continue;
        }

        let dict_start = kw_pos.saturating_sub(2048);
        let dict_slice = &data[dict_start..kw_pos];

        let Some(end_rel) = find_bytes(&data[body_start..], b"endstream") else {
            break;
        };
        let stream_end = body_start + end_rel;
        pos = stream_end + 9;
        stream_count += 1;

        let mut trimmed_end = stream_end;
        if trimmed_end > body_start && data[trimmed_end - 1] == b'\n' {
            trimmed_end -= 1;
            if trimmed_end > body_start && data[trimmed_end - 1] == b'\r' {
                trimmed_end -= 1;
            }
        } else if trimmed_end > body_start && data[trimmed_end - 1] == b'\r' {
            trimmed_end -= 1;
        }
        let raw_stream = &data[body_start..trimmed_end];
        if raw_stream.is_empty() || has_pdf_image_filter(dict_slice) {
            continue;
        }

        let inflated;
        let content = if has_pdf_flate_filter(dict_slice) {
            let Some(buf) = inflate_pdf_stream(raw_stream) else {
                continue;
            };
            inflated = buf;
            inflated.as_slice()
        } else {
            raw_stream
        };

        let text = parse_pdf_content_stream(content);
        if !text.is_empty() {
            if !out.is_empty() {
                out.push('\n');
            }
            out.push_str(&text);
        }
    }

    if stream_count == 0
        && find_bytes(data, b"BT").is_some()
        && find_bytes(data, b"ET").is_some()
    {
        let text = parse_pdf_content_stream(data);
        if !text.is_empty() {
            out.push_str(&text);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::docx::build_docx;
    use crate::markdown::parse_markdown;
    use crate::pptx::{export_slides_to_pptx, PptxSlide};
    use crate::xlsx::{write_xlsx, XlsxCell, XlsxSheet, XlsxWorkbook};
    use flate2::write::ZlibEncoder;
    use flate2::Compression;
    use std::io::Write;

    #[test]
    fn extracts_docx_xlsx_pptx_html_text_and_pdf() {
        // DOCX
        let docx = build_docx(&parse_markdown("# Quarterly Report\n\nRevenue grew 20%.")).unwrap();
        let docx_txt = extract_text_for_index("report.docx", "", &docx).unwrap();
        assert!(docx_txt.contains("Quarterly Report"));
        assert!(docx_txt.contains("Revenue grew 20%."));

        // XLSX
        let xlsx = write_xlsx(&XlsxWorkbook {
            sheets: vec![XlsxSheet {
                name: "S1".to_string(),
                cells: vec![
                    XlsxCell::string(0, 0, "Quarter"),
                    XlsxCell::number(0, 1, 2026.0),
                ],
                ..Default::default()
            }],
            ..Default::default()
        })
        .unwrap();
        let xlsx_txt = extract_text_for_index("budget.xlsx", "", &xlsx).unwrap();
        assert!(xlsx_txt.contains("Quarter 2026"));

        // PPTX
        let pptx = export_slides_to_pptx(&[PptxSlide {
            title: "Slide Headline".to_string(),
            body: "Bullet summary".to_string(),
            notes: "Speaker note".to_string(),
            ..Default::default()
        }])
        .unwrap();
        let pptx_txt = extract_text_for_index("deck.pptx", "", &pptx).unwrap();
        assert!(pptx_txt.contains("Slide Headline"));
        assert!(pptx_txt.contains("Speaker note"));

        // HTML
        let html = b"<html><script>bad()</script><body><h1>Hello</h1><p>World &amp; Rust</p></body></html>";
        let html_txt = extract_text_for_index("page.html", "text/html", html).unwrap();
        assert_eq!(html_txt, "Hello\nWorld & Rust");

        // Plain text / code + 256 KiB cap
        let big = "line of text\n".repeat(30_000);
        let capped = extract_text_for_index("notes.md", "text/markdown", big.as_bytes()).unwrap();
        assert!(capped.len() <= MAX_EXTRACTED_ATTACHMENT_BYTES);

        // Binary rejected
        assert_eq!(
            extract_text_for_index("blob.bin", "application/octet-stream", &[0, 1, 2, 3]),
            None
        );

        // PDF with FlateDecode stream
        let content_stream = b"BT /F1 12 Tf 72 720 Td (Hello \\(PDF\\)) Tj T* [(World) -200 (Index)] TJ ET";
        let mut enc = ZlibEncoder::new(Vec::new(), Compression::default());
        enc.write_all(content_stream).unwrap();
        let compressed = enc.finish().unwrap();
        let mut pdf = Vec::new();
        pdf.extend_from_slice(b"%PDF-1.4\n1 0 obj\n<< /Length ");
        pdf.extend_from_slice(compressed.len().to_string().as_bytes());
        pdf.extend_from_slice(b" /Filter /FlateDecode >>\nstream\n");
        pdf.extend_from_slice(&compressed);
        pdf.extend_from_slice(b"\nendstream\nendobj\n");
        let pdf_txt = extract_text_for_index("doc.pdf", "application/pdf", &pdf).unwrap();
        assert!(pdf_txt.contains("Hello (PDF)"));
        assert!(pdf_txt.contains("World Index"));
    }
}
