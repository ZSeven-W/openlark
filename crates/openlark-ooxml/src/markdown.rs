//! Bidirectional Markdown and HTML codecs for OpenLark document blocks.
//!
//! Covers block types (`h1`..`h6`, `paragraph`, `bullet`, `ordered`, `todo`,
//! `callout`, `quote`, `code`, `divider`, `table`, `math`, `diagram`, `image`, `file`)
//! and inline marks (`bold`, `italic`, `underline`, `strike`, `code`, `link`).

mod source;

use std::collections::BTreeMap;
use std::fmt::Write as _;

use serde::{Deserialize, Serialize};

/// An inline text run with optional formatting marks.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct MdSpan {
    pub text: String,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub marks: BTreeMap<String, String>,
}

impl MdSpan {
    pub fn plain(text: impl Into<String>) -> Self {
        Self {
            text: text.into(),
            marks: BTreeMap::new(),
        }
    }

    pub fn with_marks(text: impl Into<String>, marks: BTreeMap<String, String>) -> Self {
        Self {
            text: text.into(),
            marks,
        }
    }

    pub fn is_bold(&self) -> bool {
        self.marks.contains_key("bold")
    }

    pub fn is_italic(&self) -> bool {
        self.marks.contains_key("italic")
    }

    pub fn is_underline(&self) -> bool {
        self.marks.contains_key("underline")
    }

    pub fn is_strike(&self) -> bool {
        self.marks.contains_key("strike")
    }

    pub fn is_code(&self) -> bool {
        self.marks.contains_key("code")
    }

    pub fn link(&self) -> Option<&str> {
        self.marks.get("link").map(String::as_str)
    }

    pub fn color(&self) -> Option<&str> {
        self.marks.get("color").map(String::as_str)
    }

    pub fn bg(&self) -> Option<&str> {
        self.marks.get("bg").map(String::as_str)
    }
}

/// A structured document block shared across Markdown, HTML, and DOCX codecs.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct MdBlock {
    #[serde(rename = "type")]
    pub kind: String,
    #[serde(default)]
    pub text: String,
    #[serde(default)]
    pub props: BTreeMap<String, String>,
    #[serde(default)]
    pub spans: Vec<MdSpan>,
}

impl MdBlock {
    pub fn from_spans(kind: impl Into<String>, spans: Vec<MdSpan>) -> Self {
        let text: String = spans.iter().map(|s| s.text.as_str()).collect();
        Self {
            kind: kind.into(),
            text,
            props: BTreeMap::new(),
            spans,
        }
    }

    pub fn plain(kind: impl Into<String>, text: impl Into<String>) -> Self {
        let t = text.into();
        let spans = if t.is_empty() {
            Vec::new()
        } else {
            vec![MdSpan::plain(t.clone())]
        };
        Self {
            kind: kind.into(),
            text: t,
            props: BTreeMap::new(),
            spans,
        }
    }

    pub fn table(rows: Vec<Vec<String>>) -> Self {
        let mut props = BTreeMap::new();
        props.insert(
            "tableData".to_string(),
            serde_json::to_string(&rows).unwrap_or_else(|_| "[]".to_string()),
        );
        Self {
            kind: "table".to_string(),
            text: String::new(),
            props,
            spans: Vec::new(),
        }
    }
}

/// Parse `tableData` JSON into a rectangular string grid.
pub fn markdown_table_rows(data: Option<&str>) -> Option<Vec<Vec<String>>> {
    let raw = match data {
        None | Some("") => {
            return Some(vec![
                vec!["列 1".to_string(), "列 2".to_string(), "列 3".to_string()],
                vec![String::new(), String::new(), String::new()],
            ]);
        }
        Some(s) => s,
    };
    let rows: Vec<Vec<String>> = serde_json::from_str(raw).ok()?;
    if rows.is_empty() || rows[0].is_empty() {
        return None;
    }
    let width = rows[0].len();
    if rows.iter().any(|r| r.len() != width) {
        return None;
    }
    Some(rows)
}

pub(crate) fn normalize_crlf(input: &str) -> String {
    input.replace("\r\n", "\n").replace('\r', "\n")
}

fn is_escapable(b: u8) -> bool {
    matches!(
        b,
        b'!' | b'"'
            | b'#'
            | b'$'
            | b'%'
            | b'&'
            | b'\''
            | b'('
            | b')'
            | b'*'
            | b'+'
            | b','
            | b'-'
            | b'.'
            | b'/'
            | b':'
            | b';'
            | b'<'
            | b'='
            | b'>'
            | b'?'
            | b'@'
            | b'['
            | b'\\'
            | b']'
            | b'^'
            | b'_'
            | b'`'
            | b'{'
            | b'|'
            | b'}'
            | b'~'
    )
}

fn unescape_markdown(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut out = String::with_capacity(text.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'\\' && i + 1 < bytes.len() && is_escapable(bytes[i + 1]) {
            out.push(bytes[i + 1] as char);
            i += 2;
        } else {
            let ch = text[i..].chars().next().unwrap();
            out.push(ch);
            i += ch.len_utf8();
        }
    }
    out
}

fn closing_delimiter(text: &str, from: usize, delimiter: &str) -> Option<usize> {
    let bytes = text.as_bytes();
    let mut i = from;
    while i < bytes.len() {
        if bytes[i] == b'\\' && i + 1 < bytes.len() && is_escapable(bytes[i + 1]) {
            i += 2;
            continue;
        }
        if bytes[i] == b'`' {
            let mut size = 1;
            while i + size < bytes.len() && bytes[i + size] == b'`' {
                size += 1;
            }
            let ticks = "`".repeat(size);
            if let Some(rel) = text[i + size..].find(&ticks) {
                i = i + size + rel + size;
                continue;
            }
        }
        if text[i..].starts_with(delimiter) {
            return Some(i);
        }
        let ch = text[i..].chars().next().unwrap();
        i += ch.len_utf8();
    }
    None
}

fn find_link_at(text: &str, start: usize) -> Option<(String, String, usize)> {
    let bytes = text.as_bytes();
    let mut i = start + 1;
    let mut close = None;
    while i < bytes.len() {
        if bytes[i] == b'\\' && i + 1 < bytes.len() && is_escapable(bytes[i + 1]) {
            i += 2;
            continue;
        }
        if bytes[i] == b'`' {
            let mut size = 1;
            while i + size < bytes.len() && bytes[i + size] == b'`' {
                size += 1;
            }
            let ticks = "`".repeat(size);
            if let Some(rel) = text[i + size..].find(&ticks) {
                i = i + size + rel + size;
                continue;
            }
        }
        if bytes[i] == b']'
            && bytes.get(i + 1) == Some(&b'(') {
                close = Some(i);
                break;
            }
        let ch = text[i..].chars().next().unwrap();
        i += ch.len_utf8();
    }
    let close_idx = close?;
    let mut depth = 1usize;
    let mut j = close_idx + 2;
    while j < bytes.len() {
        if bytes[j] == b'\\' && j + 1 < bytes.len() && is_escapable(bytes[j + 1]) {
            j += 2;
            continue;
        }
        if bytes[j] == b'(' {
            depth += 1;
        } else if bytes[j] == b')' {
            depth -= 1;
            if depth == 0 {
                let raw_url = &text[close_idx + 2..j];
                if raw_url.is_empty() || raw_url.chars().any(char::is_whitespace) {
                    return None;
                }
                let label = text[start + 1..close_idx].to_string();
                let url = unescape_markdown(raw_url);
                return Some((label, url, j + 1));
            }
        }
        let ch = text[j..].chars().next().unwrap();
        j += ch.len_utf8();
    }
    None
}

fn is_internal_link(url: &str) -> bool {
    if url.starts_with("#/doc/") {
        return true;
    }
    if let Some(rest) = url.strip_prefix("#/s/").or_else(|| url.strip_prefix("#/p/")) {
        return !rest.is_empty()
            && rest.len() <= 256
            && rest
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-');
    }
    false
}

/// Tokenize one inline Markdown string into [`MdSpan`]s.
pub fn parse_inline(line: &str) -> Vec<MdSpan> {
    let mut spans: Vec<MdSpan> = Vec::new();
    parse_inline_into(line, &BTreeMap::new(), &mut spans);
    spans
}

fn push_span(spans: &mut Vec<MdSpan>, text: &str, marks: &BTreeMap<String, String>) {
    if text.is_empty() {
        return;
    }
    if let Some(prev) = spans.last_mut() {
        if &prev.marks == marks {
            prev.text.push_str(text);
            return;
        }
    }
    spans.push(MdSpan {
        text: text.to_string(),
        marks: marks.clone(),
    });
}

fn parse_inline_into(
    text: &str,
    marks: &BTreeMap<String, String>,
    spans: &mut Vec<MdSpan>,
) {
    let bytes = text.as_bytes();
    let mut plain = String::new();
    let mut i = 0;

    while i < bytes.len() {
        if bytes[i] == b'\\' && i + 1 < bytes.len() && is_escapable(bytes[i + 1]) {
            plain.push(bytes[i + 1] as char);
            i += 2;
            continue;
        }
        if bytes[i] == b'`' {
            let mut size = 1;
            while i + size < bytes.len() && bytes[i + size] == b'`' {
                size += 1;
            }
            let ticks = "`".repeat(size);
            if let Some(rel) = text[i + size..].find(&ticks) {
                let end = i + size + rel;
                if end > i + size {
                    push_span(spans, &plain, marks);
                    plain.clear();
                    let mut body = &text[i + size..end];
                    if body.starts_with(' ')
                        && body.ends_with(' ')
                        && body.chars().any(|c| !c.is_whitespace())
                    {
                        body = &body[1..body.len() - 1];
                    }
                    let mut next_marks = marks.clone();
                    next_marks.insert("code".to_string(), "1".to_string());
                    push_span(spans, body, &next_marks);
                    i = end + size;
                    continue;
                }
            }
        }
        if matches!(bytes[i], b'[' | b'!') {
            if let Some(len) = source::syntax(&text[i..]) {
                push_span(spans, &plain, marks);
                plain.clear();
                spans.push(source::literal(&text[i..i + len], marks));
                i += len;
                continue;
            }
        }
        if bytes[i] == b'[' {
            if let Some((label, url, end)) = find_link_at(text, i) {
                if !label.is_empty() {
                    push_span(spans, &plain, marks);
                    plain.clear();
                    let mut next_marks = marks.clone();
                    next_marks.insert("link".to_string(), url.clone());
                    if is_internal_link(&url) {
                        next_marks.insert("linkKind".to_string(), "text".to_string());
                    }
                    parse_inline_into(&label, &next_marks, spans);
                    i = end;
                    continue;
                }
            }
        }
        if text[i..].starts_with("<!-- -->") {
            i += 8;
            continue;
        }
        if text[i..].starts_with("<u>") {
            if let Some(rel) = text[i + 3..].find("</u>") {
                push_span(spans, &plain, marks);
                plain.clear();
                let mut next_marks = marks.clone();
                next_marks.insert("underline".to_string(), "1".to_string());
                parse_inline_into(&text[i + 3..i + 3 + rel], &next_marks, spans);
                i = i + 3 + rel + 4;
                continue;
            }
        }

        let mut matched = false;
        let rules: &[(&str, &[(&str, &str)])] = &[
            ("***", &[("bold", "1"), ("italic", "1")]),
            ("___", &[("bold", "1"), ("italic", "1")]),
            ("**", &[("bold", "1")]),
            ("__", &[("bold", "1")]),
            ("~~", &[("strike", "1")]),
            ("*", &[("italic", "1")]),
            ("_", &[("italic", "1")]),
        ];
        for &(delim, extras) in rules {
            if text[i..].starts_with(delim) {
                if let Some(end) = closing_delimiter(text, i + delim.len(), delim) {
                    if end > i + delim.len() {
                        push_span(spans, &plain, marks);
                        plain.clear();
                        let mut next_marks = marks.clone();
                        for &(k, v) in extras {
                            next_marks.insert(k.to_string(), v.to_string());
                        }
                        parse_inline_into(&text[i + delim.len()..end], &next_marks, spans);
                        i = end + delim.len();
                        matched = true;
                        break;
                    }
                }
            }
        }
        if !matched {
            let ch = text[i..].chars().next().unwrap();
            plain.push(ch);
            i += ch.len_utf8();
        }
    }
    push_span(spans, &plain, marks);
}

fn escape_inline(t: &str) -> String {
    let mut out = String::with_capacity(t.len());
    for ch in t.chars() {
        if matches!(
            ch,
            '\\' | '`' | '*' | '_' | '[' | ']' | '<' | '>' | '~' | '!' | '#' | '$' | '|'
        ) {
            out.push('\\');
        }
        out.push(ch);
    }
    out
}

fn max_backtick_run(text: &str) -> usize {
    let mut best = 0;
    let mut cur = 0;
    for b in text.bytes() {
        if b == b'`' {
            cur += 1;
            if cur > best {
                best = cur;
            }
        } else {
            cur = 0;
        }
    }
    best
}

/// Serialize inline [`MdSpan`]s back to Markdown.
pub fn serialize_inline(spans: &[MdSpan]) -> String {
    let mut result = String::new();
    for s in spans {
        let mut piece = if source::valid(s) {
            s.text.clone()
        } else if s.is_code() {
            let ticks = "`".repeat(max_backtick_run(&s.text) + 1);
            let padded = s.text.starts_with('`')
                || s.text.ends_with('`')
                || (s.text.starts_with(' ')
                    && s.text.ends_with(' ')
                    && s.text.chars().any(|c| !c.is_whitespace()));
            if padded {
                format!("{ticks} {} {ticks}", s.text)
            } else {
                format!("{ticks}{}{ticks}", s.text)
            }
        } else {
            escape_inline(&s.text)
        };

        if s.is_underline() {
            piece = format!("<u>{piece}</u>");
        }
        if s.is_strike() {
            piece = format!("~~{piece}~~");
        }
        match (s.is_bold(), s.is_italic()) {
            (true, true) => piece = format!("***{piece}***"),
            (true, false) => piece = format!("**{piece}**"),
            (false, true) => piece = format!("*{piece}*"),
            (false, false) => {}
        }
        if let Some(link) = s.link() {
            let escaped_url = link
                .replace('\\', "\\\\")
                .replace('(', "\\(")
                .replace(')', "\\)");
            piece = format!("[{piece}]({escaped_url})");
        }

        if let (Some(last), Some(first)) = (result.chars().last(), piece.chars().next()) {
            if matches!(last, '*' | '_' | '~' | '`') && last == first {
                result.push_str("<!-- -->");
            }
        }
        result.push_str(&piece);
    }
    result
}

fn escape_line(t: &str) -> String {
    let ws_len = t.len() - t.trim_start().len();
    let (ws, rest) = t.split_at(ws_len);
    if (rest.starts_with("- ") || rest.starts_with("+ ")) && rest.len() >= 2 {
        return format!("{ws}\\{}", rest);
    }
    let digits_end = rest.bytes().take_while(|b| b.is_ascii_digit()).count();
    if digits_end > 0 {
        let after = &rest[digits_end..];
        if after.starts_with(". ") || after.starts_with(") ") {
            return format!("{ws}{}\\{}", &rest[..digits_end], after);
        }
    }
    if rest.len() >= 3 && rest.bytes().all(|b| b == b'-') {
        return format!("{ws}\\{rest}");
    }
    t.to_string()
}

fn code_fence(text: &str) -> String {
    let longest = max_backtick_run(text).max(2);
    "`".repeat(longest + 1)
}

fn table_cell_to_markdown(cell: &str) -> String {
    let mut out = String::with_capacity(cell.len());
    let chars: Vec<char> = cell.chars().collect();
    let first_non_ws = chars.iter().position(|c| !c.is_whitespace());
    let last_non_ws = chars.iter().rposition(|c| !c.is_whitespace());
    for (idx, &ch) in chars.iter().enumerate() {
        let is_edge_ws = match (first_non_ws, last_non_ws) {
            (None, _) => true,
            (Some(a), Some(b)) => idx < a || idx > b,
            _ => false,
        };
        if is_edge_ws && ch.is_whitespace() {
            let _ = write!(out, "&#{};", ch as u32);
            continue;
        }
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '\\' => out.push_str("\\\\"),
            '|' | '`' | '*' | '_' | '[' | ']' | '!' | '~' => {
                out.push('\\');
                out.push(ch);
            }
            '\r' => out.push_str("&#13;"),
            '\n' => out.push_str("<br>"),
            '\t' => out.push_str("&#9;"),
            _ => out.push(ch),
        }
    }
    out
}

fn table_cell_from_markdown(cell: &str) -> String {
    let input = cell.trim();
    let bytes = input.as_bytes();
    let mut out = String::with_capacity(input.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'\\' && i + 1 < bytes.len() && is_escapable(bytes[i + 1]) {
            out.push(bytes[i + 1] as char);
            i += 2;
            continue;
        }
        if bytes[i] == b'<' {
            let lower = input[i..].to_ascii_lowercase();
            if lower.starts_with("<br>") || lower.starts_with("<br/>") || lower.starts_with("<br />") {
                if let Some(gt) = input[i..].find('>') {
                    out.push('\n');
                    i += gt + 1;
                    continue;
                }
            }
        }
        if bytes[i] == b'&' {
            if let Some(semi) = input[i + 1..].find(';') {
                let entity = &input[i + 1..i + 1 + semi];
                if let Some(decoded) = decode_single_entity(entity) {
                    out.push_str(&decoded);
                    i += semi + 2;
                    continue;
                }
            }
        }
        let ch = input[i..].chars().next().unwrap();
        out.push(ch);
        i += ch.len_utf8();
    }
    out
}

fn parse_table_row(line: &str) -> Option<Vec<String>> {
    let trimmed = line.trim();
    let bytes = trimmed.as_bytes();
    let mut cells = Vec::new();
    let mut cell = String::new();
    let mut has_pipe = false;
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'\\' && i + 1 < bytes.len() {
            cell.push('\\');
            let next = trimmed[i + 1..].chars().next().unwrap();
            cell.push(next);
            i += 1 + next.len_utf8();
            continue;
        }
        if bytes[i] == b'|' {
            has_pipe = true;
            cells.push(std::mem::take(&mut cell));
            i += 1;
        } else {
            let ch = trimmed[i..].chars().next().unwrap();
            cell.push(ch);
            i += ch.len_utf8();
        }
    }
    cells.push(cell);
    if !has_pipe {
        return None;
    }
    if trimmed.starts_with('|') {
        cells.remove(0);
    }
    if trimmed.ends_with('|') && cells.last().is_some_and(String::is_empty) {
        cells.pop();
    }
    Some(cells)
}

fn is_table_divider_cell(cell: &str) -> bool {
    let t = cell.trim();
    let core = t.strip_prefix(':').unwrap_or(t);
    let core = core.strip_suffix(':').unwrap_or(core);
    core.len() >= 3 && core.bytes().all(|b| b == b'-')
}

fn is_divider_line(line: &str) -> bool {
    let t = line.trim();
    t.len() >= 3 && (t.bytes().all(|b| b == b'-') || t.bytes().all(|b| b == b'*') || t.bytes().all(|b| b == b'_'))
}

fn parse_fence_open(line: &str) -> Option<(usize, String)> {
    let backticks = line.bytes().take_while(|&b| b == b'`').count();
    if backticks < 3 {
        return None;
    }
    let rest = line[backticks..].trim();
    if rest.contains('`') || rest.chars().any(char::is_whitespace) {
        return None;
    }
    Some((backticks, rest.to_string()))
}

fn is_fence_close(line: &str, min_ticks: usize) -> bool {
    let t = line.trim();
    t.len() >= min_ticks && t.bytes().all(|b| b == b'`')
}

fn parse_callout_line(rest: &str) -> Option<(BTreeMap<String, String>, String)> {
    // Format: [!CALLOUT] body  OR  [!CALLOUT emoji=💡 color=1] body
    if !rest.starts_with("[!CALLOUT") {
        return None;
    }
    let close = rest.find(']')?;
    let meta = rest["[!CALLOUT".len()..close].trim();
    let body = rest[close + 1..].trim_start();
    let mut props = BTreeMap::new();
    for token in meta.split_whitespace() {
        if let Some((k, v)) = token.split_once('=') {
            let clean_v = v.trim_matches('"').trim_matches('\'');
            if !clean_v.is_empty() && matches!(k, "emoji" | "color") {
                props.insert(k.to_string(), clean_v.to_string());
            }
        }
    }
    Some((props, body.to_string()))
}

/// Parse Markdown text into [`MdBlock`]s.
pub fn parse_markdown(md: &str) -> Vec<MdBlock> {
    let norm = normalize_crlf(md);
    let lines: Vec<&str> = norm.split('\n').collect();
    let mut blocks = Vec::new();
    let mut i = 0;

    while i < lines.len() {
        let line = lines[i];
        let trimmed = line.trim();
        if trimmed.is_empty() {
            if i + 1 < lines.len() {
                source::blank(blocks.last_mut());
            }
            i += 1;
            continue;
        }

        // Block math $$...$$
        if let Some(after_open) = trimmed.strip_prefix("$$") {
            if let Some(inline_math) = after_open.strip_suffix("$$") {
                blocks.push(MdBlock {
                    kind: "math".to_string(),
                    text: inline_math.to_string(),
                    props: BTreeMap::new(),
                    spans: Vec::new(),
                });
                i += 1;
                continue;
            }
            let mut body = Vec::new();
            if !after_open.is_empty() {
                body.push(after_open.to_string());
            }
            i += 1;
            while i < lines.len() && lines[i].trim() != "$$" {
                body.push(lines[i].to_string());
                i += 1;
            }
            i += 1;
            blocks.push(MdBlock {
                kind: "math".to_string(),
                text: body.join("\n"),
                props: BTreeMap::new(),
                spans: Vec::new(),
            });
            continue;
        }

        // Fenced code
        if let Some((ticks, lang)) = parse_fence_open(line) {
            let mut body = Vec::new();
            i += 1;
            while i < lines.len() && !is_fence_close(lines[i], ticks) {
                body.push(lines[i]);
                i += 1;
            }
            i += 1;
            let text = body.join("\n");
            if lang == "mermaid" {
                blocks.push(MdBlock {
                    kind: "diagram".to_string(),
                    text,
                    props: BTreeMap::new(),
                    spans: Vec::new(),
                });
            } else {
                let mut props = BTreeMap::new();
                if !lang.is_empty() {
                    props.insert("lang".to_string(), lang);
                }
                blocks.push(MdBlock {
                    kind: "code".to_string(),
                    text,
                    props,
                    spans: Vec::new(),
                });
            }
            continue;
        }

        // Divider
        if is_divider_line(line) {
            blocks.push(MdBlock::plain("divider", ""));
            i += 1;
            continue;
        }

        // Headings h1..h9
        let hashes = line.bytes().take_while(|&b| b == b'#').count();
        if (1..=9).contains(&hashes) && line.as_bytes().get(hashes) == Some(&b' ') {
            let spans = parse_inline(&line[hashes + 1..]);
            blocks.push(MdBlock::from_spans(format!("h{hashes}"), spans));
            i += 1;
            continue;
        }

        // Callout or Quote
        if let Some(after_quote) = line.strip_prefix("> ") {
            if let Some((props, body)) = parse_callout_line(after_quote) {
                let spans = parse_inline(&body);
                let mut block = MdBlock::from_spans("callout", spans);
                block.props = props;
                blocks.push(block);
            } else {
                let spans = parse_inline(after_quote);
                blocks.push(MdBlock::from_spans("quote", spans));
            }
            i += 1;
            continue;
        }

        // Standalone image ![alt](url)
        if let Some(rest) = line.strip_prefix("![") {
            if let Some((alt, after_alt)) = rest.split_once("](") {
                if let Some(url) = after_alt.strip_suffix(')') {
                    if !alt.contains(']') && !url.is_empty()
                        && (!url.chars().any(char::is_whitespace)
                            || (url.starts_with('<') && url.ends_with('>'))) {
                        let mut props = BTreeMap::new();
                        props.insert("url".to_string(), url.to_string());
                        props.insert(
                            "name".to_string(),
                            if alt.is_empty() {
                                "图片".to_string()
                            } else {
                                alt.to_string()
                            },
                        );
                        blocks.push(MdBlock {
                            kind: "image".to_string(),
                            text: String::new(),
                            props,
                            spans: Vec::new(),
                        });
                        i += 1;
                        continue;
                    }
                }
            }
        }

        // Lists: todo, bullet, ordered
        if let Some((indent, kind, checked, body)) = parse_list_line(line) {
            let spans = parse_inline(body);
            let mut block = MdBlock::from_spans(kind, spans);
            block.props.insert("indent".to_string(), indent.to_string());
            if let Some(chk) = checked {
                block
                    .props
                    .insert("checked".to_string(), if chk { "true" } else { "" }.to_string());
            }
            blocks.push(block);
            i += 1;
            continue;
        }

        // GFM Table
        if let Some(header) = parse_table_row(line) {
            if !header.is_empty() && i + 1 < lines.len() {
                if let Some(divider) = parse_table_row(lines[i + 1]) {
                    if divider.len() == header.len()
                        && divider.iter().all(|c| is_table_divider_cell(c))
                    {
                        let mut rows = vec![header
                            .iter()
                            .map(|c| table_cell_from_markdown(c))
                            .collect::<Vec<_>>()];
                        i += 2;
                        while i < lines.len() {
                            let Some(row) = parse_table_row(lines[i]) else {
                                break;
                            };
                            if row.len() > header.len() {
                                break;
                            }
                            let mut vals: Vec<String> = row
                                .iter()
                                .map(|c| table_cell_from_markdown(c))
                                .collect();
                            vals.resize(header.len(), String::new());
                            rows.push(vals);
                            i += 1;
                        }
                        blocks.push(MdBlock::table(rows));
                        continue;
                    }
                }
            }
        }

        // Default paragraph
        let spans = parse_inline(line);
        blocks.push(MdBlock::from_spans("paragraph", spans));
        i += 1;
    }

    blocks
}

fn parse_list_line(line: &str) -> Option<(usize, &'static str, Option<bool>, &str)> {
    let mut ws_cols = 0usize;
    let mut byte_idx = 0usize;
    for ch in line.chars() {
        if ch == ' ' {
            ws_cols += 1;
            byte_idx += 1;
        } else if ch == '\t' {
            ws_cols += 2;
            byte_idx += 1;
        } else {
            break;
        }
    }
    let indent = (ws_cols / 2).min(4);
    let rest = &line[byte_idx..];

    // Todo: - [ ] / - [x] / * [ ] / + [X]
    if rest.starts_with("- ") || rest.starts_with("* ") || rest.starts_with("+ ") {
        let after_marker = &rest[2..];
        if let Some(body) = after_marker.strip_prefix("[ ] ") {
            return Some((indent, "todo", Some(false), body));
        }
        if let Some(body) = after_marker
            .strip_prefix("[x] ")
            .or_else(|| after_marker.strip_prefix("[X] "))
        {
            return Some((indent, "todo", Some(true), body));
        }
        return Some((indent, "bullet", None, after_marker));
    }

    // Ordered: 1. or 1)
    let digits = rest.bytes().take_while(|b| b.is_ascii_digit()).count();
    if digits > 0 {
        let after = &rest[digits..];
        if let Some(body) = after.strip_prefix(". ").or_else(|| after.strip_prefix(") ")) {
            return Some((indent, "ordered", None, body));
        }
    }
    None
}

/// Serialize [`MdBlock`]s into Markdown.
pub fn to_markdown(blocks: &[MdBlock]) -> String {
    render_markdown(blocks, false)
}

/// Project a CRDT replica using its existing wire representation: one line
/// per paragraph and a blank separator on each side of each table. Source
/// spacing is an import/export concern and may differ between replicas.
pub fn to_collab_markdown(blocks: &[MdBlock]) -> String {
    render_markdown(blocks, true)
}

fn render_markdown(blocks: &[MdBlock], collaborative: bool) -> String {
    let mut out: Vec<String> = Vec::new();
    let mut ordered_no = 0usize;

    for (idx, b) in blocks.iter().enumerate() {
        if !collaborative && idx > 0 {
            source::separate(&mut out, &blocks[idx - 1]);
        }
        if b.kind == "title" {
            continue;
        }
        let indent = b
            .props
            .get("indent")
            .and_then(|s| s.parse::<usize>().ok())
            .unwrap_or(0)
            .min(8);
        let pad = "  ".repeat(indent);
        let inline = if !b.spans.is_empty() {
            serialize_inline(&b.spans)
        } else {
            serialize_inline(&[MdSpan::plain(b.text.clone())])
        };

        if let Some(lvl_str) = b.kind.strip_prefix('h') {
            if let Ok(lvl) = lvl_str.parse::<usize>() {
                if (1..=9).contains(&lvl) {
                    ordered_no = 0;
                    out.push(format!("{} {inline}", "#".repeat(lvl)));
                    continue;
                }
            }
        }

        match b.kind.as_str() {
            "quote" => {
                ordered_no = 0;
                out.push(format!("> {inline}"));
            }
            "callout" => {
                ordered_no = 0;
                let mut meta = Vec::new();
                if let Some(emoji) = b.props.get("emoji").filter(|s| !s.is_empty()) {
                    meta.push(format!("emoji={emoji}"));
                }
                if let Some(color) = b.props.get("color").filter(|s| !s.is_empty()) {
                    meta.push(format!("color={color}"));
                }
                let tag = if meta.is_empty() {
                    "[!CALLOUT]".to_string()
                } else {
                    format!("[!CALLOUT {}]", meta.join(" "))
                };
                out.push(format!("> {tag} {inline}"));
            }
            "code" => {
                ordered_no = 0;
                let fence = code_fence(&b.text);
                let lang = b.props.get("lang").map(String::as_str).unwrap_or("");
                out.push(format!("{fence}{lang}"));
                out.push(b.text.clone());
                out.push(fence);
            }
            "math" => {
                ordered_no = 0;
                if b.text.contains('\n') {
                    out.push("$$".to_string());
                    out.push(b.text.clone());
                    out.push("$$".to_string());
                } else {
                    out.push(format!("$${}$$", b.text));
                }
            }
            "diagram" => {
                ordered_no = 0;
                let fence = code_fence(&b.text);
                out.push(format!("{fence}mermaid"));
                out.push(b.text.clone());
                out.push(fence);
            }
            "divider" => {
                ordered_no = 0;
                out.push("---".to_string());
            }
            "table" => {
                ordered_no = 0;
                if let Some(rows) = markdown_table_rows(b.props.get("tableData").map(String::as_str)) {
                    if collaborative {
                        out.push(String::new());
                    }
                    let fmt_row = |cells: &[String]| -> String {
                        let inner: Vec<String> =
                            cells.iter().map(|c| table_cell_to_markdown(c)).collect();
                        format!("| {} |", inner.join(" | "))
                    };
                    out.push(fmt_row(&rows[0]));
                    let sep: Vec<&str> = rows[0].iter().map(|_| "---").collect();
                    out.push(format!("| {} |", sep.join(" | ")));
                    for r in &rows[1..] {
                        out.push(fmt_row(r));
                    }
                    if collaborative {
                        out.push(String::new());
                    }
                }
            }
            "image" => {
                ordered_no = 0;
                let name = b.props.get("name").map(String::as_str).unwrap_or("图片");
                let url = b.props.get("url").map(String::as_str).unwrap_or("");
                out.push(format!("![{name}]({url})"));
            }
            "file" => {
                ordered_no = 0;
                let name = b
                    .props
                    .get("name")
                    .map(String::as_str)
                    .unwrap_or(if b.text.is_empty() { "附件" } else { &b.text });
                let url = b.props.get("url").map(String::as_str).unwrap_or("");
                out.push(format!("[{name}]({url})"));
            }
            "bullet" => {
                ordered_no = 0;
                out.push(format!("{pad}- {inline}"));
            }
            "todo" => {
                ordered_no = 0;
                let mark = if b.props.get("checked").map(String::as_str) == Some("true") {
                    "x"
                } else {
                    " "
                };
                out.push(format!("{pad}- [{mark}] {inline}"));
            }
            "toggle" => {
                ordered_no = 0;
                out.push(format!("{pad}- ▸ {inline}"));
            }
            "ordered" => {
                ordered_no += 1;
                out.push(format!("{pad}{ordered_no}. {inline}"));
            }
            _ => {
                ordered_no = 0;
                out.push(escape_line(&inline));
            }
        }
    }

    if out.is_empty() {
        String::new()
    } else {
        format!("{}\n", out.join("\n"))
    }
}

// ---------- HTML codec ----------

fn escape_html(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for ch in text.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            _ => out.push(ch),
        }
    }
    out
}

fn decode_single_entity(entity: &str) -> Option<String> {
    match entity.to_ascii_lowercase().as_str() {
        "amp" => Some("&".to_string()),
        "lt" => Some("<".to_string()),
        "gt" => Some(">".to_string()),
        "quot" => Some("\"".to_string()),
        "apos" | "#39" => Some("'".to_string()),
        "nbsp" => Some(" ".to_string()),
        _ => {
            let num = entity.strip_prefix('#')?;
            let cp = if let Some(hex) = num.strip_prefix('x').or_else(|| num.strip_prefix('X')) {
                u32::from_str_radix(hex, 16).ok()?
            } else {
                num.parse::<u32>().ok()?
            };
            if cp == 0 || cp > 0x10_ffff || (0xd800..=0xdfff).contains(&cp) {
                return None;
            }
            char::from_u32(cp).map(|c| c.to_string())
        }
    }
}

pub(crate) fn decode_html_entities(text: &str) -> String {
    if !text.contains('&') {
        return text.to_string();
    }
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(amp) = rest.find('&') {
        out.push_str(&rest[..amp]);
        if let Some(semi) = rest[amp + 1..].find(';') {
            let entity = &rest[amp + 1..amp + 1 + semi];
            if let Some(decoded) = decode_single_entity(entity) {
                out.push_str(&decoded);
                rest = &rest[amp + 1 + semi + 1..];
                continue;
            }
        }
        out.push('&');
        rest = &rest[amp + 1..];
    }
    out.push_str(rest);
    out
}

fn safe_html_href(url: Option<&str>) -> Option<&str> {
    let trimmed = url?.trim();
    if trimmed.is_empty() {
        return None;
    }
    if trimmed.starts_with("#/") || trimmed.starts_with('/') {
        return Some(trimmed);
    }
    let lower = trimmed.to_ascii_lowercase();
    if lower.starts_with("http://") || lower.starts_with("https://") || lower.starts_with("mailto:") {
        Some(trimmed)
    } else {
        None
    }
}

fn render_spans_to_html(spans: &[MdSpan]) -> String {
    let mut out = String::new();
    for span in spans {
        let mut s = escape_html(&span.text).replace('\n', "<br/>");
        if span.is_code() {
            s = format!("<code>{s}</code>");
        }
        if span.is_bold() {
            s = format!("<strong>{s}</strong>");
        }
        if span.is_italic() {
            s = format!("<em>{s}</em>");
        }
        if span.is_underline() {
            s = format!("<u>{s}</u>");
        }
        if span.is_strike() {
            s = format!("<del>{s}</del>");
        }
        if let Some(href) = safe_html_href(span.link()) {
            s = format!(r#"<a href="{}">{s}</a>"#, escape_html(href));
        }
        out.push_str(&s);
    }
    out
}

/// Serialize document [`MdBlock`]s into semantic, XSS-safe HTML.
pub fn blocks_to_html(blocks: &[MdBlock]) -> String {
    let mut out: Vec<String> = Vec::new();
    let mut list_kind: Option<&'static str> = None;

    let close_list = |kind: &mut Option<&'static str>, out: &mut Vec<String>| {
        if let Some(tag) = kind.take() {
            out.push(format!("</{tag}>"));
        }
    };

    for b in blocks {
        if b.kind == "title" {
            continue;
        }
        let spans_slice: Vec<MdSpan> = if b.spans.is_empty() && !b.text.is_empty() {
            vec![MdSpan::plain(b.text.clone())]
        } else {
            b.spans.clone()
        };

        if b.kind == "bullet" || b.kind == "todo" {
            if list_kind != Some("ul") {
                close_list(&mut list_kind, &mut out);
                out.push("<ul>".to_string());
                list_kind = Some("ul");
            }
            let prefix = if b.kind == "todo" {
                let checked = if b.props.get("checked").map(String::as_str) == Some("true") {
                    " checked"
                } else {
                    ""
                };
                format!(r#"<input type="checkbox" disabled{checked}/> "#)
            } else {
                String::new()
            };
            out.push(format!("<li>{prefix}{}</li>", render_spans_to_html(&spans_slice)));
            continue;
        }
        if b.kind == "ordered" {
            if list_kind != Some("ol") {
                close_list(&mut list_kind, &mut out);
                out.push("<ol>".to_string());
                list_kind = Some("ol");
            }
            out.push(format!("<li>{}</li>", render_spans_to_html(&spans_slice)));
            continue;
        }
        close_list(&mut list_kind, &mut out);

        if let Some(lvl_str) = b.kind.strip_prefix('h') {
            if let Ok(lvl) = lvl_str.parse::<usize>() {
                if (1..=9).contains(&lvl) {
                    let capped = lvl.min(6);
                    out.push(format!(
                        "<h{capped}>{}</h{capped}>",
                        render_spans_to_html(&spans_slice)
                    ));
                    continue;
                }
            }
        }

        match b.kind.as_str() {
            "quote" => {
                out.push(format!(
                    "<blockquote>{}</blockquote>",
                    render_spans_to_html(&spans_slice)
                ));
            }
            "callout" => {
                let mut attrs = String::from(r#" data-callout="true""#);
                if let Some(emoji) = b.props.get("emoji").filter(|s| !s.is_empty()) {
                    let _ = write!(attrs, r#" data-emoji="{}""#, escape_html(emoji));
                }
                if let Some(color) = b.props.get("color").filter(|s| !s.is_empty()) {
                    let _ = write!(attrs, r#" data-color="{}""#, escape_html(color));
                }
                out.push(format!(
                    "<blockquote{attrs}>{}</blockquote>",
                    render_spans_to_html(&spans_slice)
                ));
            }
            "code" | "diagram" | "math" => {
                let lang = match b.props.get("lang") {
                    Some(l) if !l.is_empty() => format!(r#" class="language-{}""#, escape_html(l)),
                    _ => String::new(),
                };
                let raw = if !b.text.is_empty() {
                    b.text.clone()
                } else {
                    b.spans.iter().map(|s| s.text.as_str()).collect()
                };
                out.push(format!("<pre><code{lang}>{}</code></pre>", escape_html(&raw)));
            }
            "divider" => out.push("<hr/>".to_string()),
            "table" => {
                if let Some(rows) = markdown_table_rows(b.props.get("tableData").map(String::as_str)) {
                    let has_header = b.props.get("tableHeader").map(String::as_str) != Some("none");
                    let mut table_html = String::from("<table>");
                    for (ri, row) in rows.iter().enumerate() {
                        let tag = if has_header && ri == 0 { "th" } else { "td" };
                        table_html.push_str("<tr>");
                        for cell in row {
                            let _ = write!(table_html, "<{tag}>{}</{tag}>", escape_html(cell));
                        }
                        table_html.push_str("</tr>");
                    }
                    table_html.push_str("</table>");
                    out.push(table_html);
                }
            }
            "image" => {
                let src = safe_html_href(b.props.get("url").map(String::as_str));
                let alt = escape_html(b.props.get("name").map(String::as_str).unwrap_or("image"));
                if let Some(u) = src {
                    out.push(format!(r#"<img src="{}" alt="{alt}"/>"#, escape_html(u)));
                } else {
                    out.push(format!("<p>[{alt}]</p>"));
                }
            }
            _ => {
                out.push(format!("<p>{}</p>", render_spans_to_html(&spans_slice)));
            }
        }
    }

    close_list(&mut list_kind, &mut out);
    out.join("\n")
}

fn strip_tag_block(input: &str, open_prefix: &str, close_tag: &str) -> String {
    let mut cur = input.to_string();
    loop {
        let lower = cur.to_ascii_lowercase();
        let Some(start) = lower.find(open_prefix) else {
            break;
        };
        let after = start + open_prefix.len();
        // Ensure boundary after tag name
        if let Some(&b) = cur.as_bytes().get(after) {
            if !b.is_ascii_whitespace() && b != b'>' {
                // Skip false match by slicing past it
                let tail = strip_tag_block(&cur[after..], open_prefix, close_tag);
                return format!("{}{}", &cur[..after], tail);
            }
        }
        if let Some(end_rel) = lower[after..].find(close_tag) {
            let end = after + end_rel + close_tag.len();
            cur.replace_range(start..end, "");
        } else {
            cur.truncate(start);
            break;
        }
    }
    cur
}

fn strip_html_comments(input: &str) -> String {
    let mut cur = input.to_string();
    while let Some(start) = cur.find("<!--") {
        if let Some(end_rel) = cur[start + 4..].find("-->") {
            cur.replace_range(start..start + 4 + end_rel + 3, "");
        } else {
            cur.truncate(start);
            break;
        }
    }
    cur
}

fn extract_html_attr(attrs: &str, name: &str) -> Option<String> {
    let lower = attrs.to_ascii_lowercase();
    let needle = format!("{name}=");
    let mut search_from = 0;
    while let Some(rel) = lower[search_from..].find(&needle) {
        let idx = search_from + rel;
        if idx > 0 && attrs.as_bytes()[idx - 1].is_ascii_alphanumeric() {
            search_from = idx + needle.len();
            continue;
        }
        let after_eq = attrs[idx + needle.len()..].trim_start();
        if let Some(rest) = after_eq.strip_prefix('"') {
            let end = rest.find('"')?;
            return Some(decode_html_entities(&rest[..end]));
        }
        if let Some(rest) = after_eq.strip_prefix('\'') {
            let end = rest.find('\'')?;
            return Some(decode_html_entities(&rest[..end]));
        }
        let end = after_eq
            .find(|c: char| c.is_whitespace() || c == '>')
            .unwrap_or(after_eq.len());
        return Some(decode_html_entities(&after_eq[..end]));
    }
    None
}

fn parse_inline_html(html: &str) -> Vec<MdSpan> {
    let mut spans: Vec<MdSpan> = Vec::new();
    let mut stack: Vec<(String, BTreeMap<String, String>)> = Vec::new();

    let active_marks = |stk: &[(String, BTreeMap<String, String>)]| -> BTreeMap<String, String> {
        let mut out = BTreeMap::new();
        for (_, m) in stk {
            for (k, v) in m {
                out.insert(k.clone(), v.clone());
            }
        }
        out
    };

    let mut pos = 0;
    while pos < html.len() {
        let Some(lt_rel) = html[pos..].find('<') else {
            let decoded = decode_html_entities(&html[pos..]);
            push_span(&mut spans, &decoded, &active_marks(&stack));
            break;
        };
        if lt_rel > 0 {
            let decoded = decode_html_entities(&html[pos..pos + lt_rel]);
            push_span(&mut spans, &decoded, &active_marks(&stack));
        }
        let tag_start = pos + lt_rel;
        let Some(gt_rel) = html[tag_start..].find('>') else {
            let decoded = decode_html_entities(&html[tag_start..]);
            push_span(&mut spans, &decoded, &active_marks(&stack));
            break;
        };
        let tag_raw = &html[tag_start + 1..tag_start + gt_rel];
        pos = tag_start + gt_rel + 1;

        let trimmed = tag_raw.trim();
        if let Some(close_name) = trimmed.strip_prefix('/') {
            let name = close_name.trim().to_ascii_lowercase();
            if let Some(idx) = stack.iter().rposition(|(t, _)| t == &name) {
                stack.remove(idx);
            }
            continue;
        }
        let self_closing = trimmed.ends_with('/');
        let inner = trimmed.strip_suffix('/').unwrap_or(trimmed).trim();
        let (tag_name, attrs) = match inner.find(char::is_whitespace) {
            Some(ws) => (&inner[..ws], &inner[ws..]),
            None => (inner, ""),
        };
        let name = tag_name.to_ascii_lowercase();
        if name == "br" {
            push_span(&mut spans, "\n", &active_marks(&stack));
            continue;
        }
        if self_closing {
            continue;
        }
        let mut m = BTreeMap::new();
        match name.as_str() {
            "strong" | "b" => {
                m.insert("bold".to_string(), "1".to_string());
                stack.push((name, m));
            }
            "em" | "i" => {
                m.insert("italic".to_string(), "1".to_string());
                stack.push((name, m));
            }
            "u" => {
                m.insert("underline".to_string(), "1".to_string());
                stack.push((name, m));
            }
            "del" | "s" | "strike" => {
                m.insert("strike".to_string(), "1".to_string());
                stack.push((name, m));
            }
            "code" => {
                m.insert("code".to_string(), "1".to_string());
                stack.push((name, m));
            }
            "a" => {
                if let Some(href) = extract_html_attr(attrs, "href") {
                    if let Some(safe) = safe_html_href(Some(&href)) {
                        m.insert("link".to_string(), safe.to_string());
                    }
                }
                stack.push((name, m));
            }
            _ => {}
        }
    }
    spans
}

fn find_next_html_block(s: &str) -> Option<(String, String, String, usize)> {
    let lower = s.to_ascii_lowercase();
    let tags = [
        "h1", "h2", "h3", "h4", "h5", "h6", "p", "blockquote", "pre", "ul", "ol", "table", "hr",
        "img",
    ];
    let mut best_pos = usize::MAX;
    let mut best_tag = "";

    for &tag in &tags {
        let needle = format!("<{tag}");
        let mut from = 0;
        while let Some(rel) = lower[from..].find(&needle) {
            let pos = from + rel;
            let after = pos + needle.len();
            if let Some(&b) = s.as_bytes().get(after) {
                if b.is_ascii_whitespace() || b == b'>' || b == b'/' {
                    if pos < best_pos {
                        best_pos = pos;
                        best_tag = tag;
                    }
                    break;
                }
            }
            from = after;
        }
    }
    if best_pos == usize::MAX {
        return None;
    }

    let gt_rel = s[best_pos..].find('>')?;
    let attrs_start = best_pos + 1 + best_tag.len();
    let attrs = s[attrs_start..best_pos + gt_rel]
        .trim_end_matches('/')
        .to_string();
    let after_open = best_pos + gt_rel + 1;

    if best_tag == "hr" || best_tag == "img" {
        return Some((best_tag.to_string(), attrs, String::new(), after_open));
    }

    let close_needle = format!("</{best_tag}>");
    if let Some(close_rel) = lower[after_open..].find(&close_needle) {
        let inner = s[after_open..after_open + close_rel].to_string();
        Some((
            best_tag.to_string(),
            attrs,
            inner,
            after_open + close_rel + close_needle.len(),
        ))
    } else {
        Some((best_tag.to_string(), attrs, String::new(), after_open))
    }
}

fn extract_tag_segments<'a>(input: &'a str, tag: &str) -> Vec<(String, &'a str)> {
    let lower = input.to_ascii_lowercase();
    let open = format!("<{tag}");
    let close = format!("</{tag}>");
    let mut res = Vec::new();
    let mut pos = 0;
    while let Some(rel) = lower[pos..].find(&open) {
        let start = pos + rel;
        let after_name = start + open.len();
        if let Some(&b) = input.as_bytes().get(after_name) {
            if !b.is_ascii_whitespace() && b != b'>' {
                pos = after_name;
                continue;
            }
        }
        let Some(gt_rel) = input[after_name..].find('>') else {
            break;
        };
        let attrs = input[after_name..after_name + gt_rel].to_string();
        let inner_start = after_name + gt_rel + 1;
        let Some(close_rel) = lower[inner_start..].find(&close) else {
            break;
        };
        let inner = &input[inner_start..inner_start + close_rel];
        res.push((attrs, inner));
        pos = inner_start + close_rel + close.len();
    }
    res
}

/// Parse sanitized HTML into [`MdBlock`]s.
pub fn parse_html(html: &str) -> Vec<MdBlock> {
    let mut cleaned = strip_tag_block(html, "<script", "</script>");
    cleaned = strip_tag_block(&cleaned, "<style", "</style>");
    cleaned = strip_html_comments(&cleaned);
    let cleaned = cleaned.trim();
    if cleaned.is_empty() {
        return Vec::new();
    }

    let mut blocks = Vec::new();
    let mut pos = 0;
    while pos < cleaned.len() {
        let Some((tag, attrs, inner, consumed)) = find_next_html_block(&cleaned[pos..]) else {
            break;
        };
        pos += consumed;

        match tag.as_str() {
            "hr" => blocks.push(MdBlock::plain("divider", "")),
            "img" => {
                let mut props = BTreeMap::new();
                if let Some(src) = extract_html_attr(&attrs, "src") {
                    if let Some(safe) = safe_html_href(Some(&src)) {
                        props.insert("url".to_string(), safe.to_string());
                    }
                }
                let alt = extract_html_attr(&attrs, "alt").unwrap_or_else(|| "image".to_string());
                props.insert("name".to_string(), alt);
                blocks.push(MdBlock {
                    kind: "image".to_string(),
                    text: String::new(),
                    props,
                    spans: Vec::new(),
                });
            }
            "pre" => {
                let codes = extract_tag_segments(&inner, "code");
                let (lang, raw_code) = if let Some((c_attrs, c_inner)) = codes.first() {
                    let cls = extract_html_attr(c_attrs, "class").unwrap_or_default();
                    let lang = cls
                        .split_whitespace()
                        .find_map(|tok| tok.strip_prefix("language-"))
                        .map(ToString::to_string);
                    (lang, decode_html_entities(c_inner))
                } else {
                    (None, decode_html_entities(&inner))
                };
                let text = raw_code
                    .strip_prefix('\n')
                    .unwrap_or(&raw_code)
                    .strip_suffix('\n')
                    .unwrap_or(&raw_code)
                    .to_string();
                let mut props = BTreeMap::new();
                if let Some(l) = lang {
                    if !l.is_empty() {
                        props.insert("lang".to_string(), l);
                    }
                }
                blocks.push(MdBlock {
                    kind: "code".to_string(),
                    text,
                    props,
                    spans: Vec::new(),
                });
            }
            "ul" | "ol" => {
                for (_, raw_li) in extract_tag_segments(&inner, "li") {
                    let li = raw_li.trim();
                    let lower_li = li.to_ascii_lowercase();
                    if tag == "ul" && lower_li.starts_with("<input") {
                        if let Some(gt) = li.find('>') {
                            let input_tag = &li[..gt + 1];
                            let is_checkbox = extract_html_attr(input_tag, "type")
                                .is_some_and(|t| t.eq_ignore_ascii_case("checkbox"));
                            if is_checkbox {
                                let checked = input_tag.to_ascii_lowercase().contains("checked");
                                let spans = parse_inline_html(li[gt + 1..].trim());
                                let mut block = MdBlock::from_spans("todo", spans);
                                block.props.insert(
                                    "checked".to_string(),
                                    if checked { "true" } else { "false" }.to_string(),
                                );
                                blocks.push(block);
                                continue;
                            }
                        }
                    }
                    let spans = parse_inline_html(li);
                    blocks.push(MdBlock::from_spans(
                        if tag == "ol" { "ordered" } else { "bullet" },
                        spans,
                    ));
                }
            }
            "table" => {
                let mut rows: Vec<Vec<String>> = Vec::new();
                for (_, tr_inner) in extract_tag_segments(&inner, "tr") {
                    let mut row = Vec::new();
                    let mut scan = 0;
                    let tr_lower = tr_inner.to_ascii_lowercase();
                    while scan < tr_inner.len() {
                        let next_th = tr_lower[scan..].find("<th").map(|p| (p, "th"));
                        let next_td = tr_lower[scan..].find("<td").map(|p| (p, "td"));
                        let chosen = match (next_th, next_td) {
                            (Some(a), Some(b)) => Some(if a.0 <= b.0 { a } else { b }),
                            (Some(a), None) | (None, Some(a)) => Some(a),
                            (None, None) => None,
                        };
                        let Some((rel, cell_tag)) = chosen else {
                            break;
                        };
                        let cell_start = scan + rel;
                        let Some(gt_rel) = tr_inner[cell_start..].find('>') else {
                            break;
                        };
                        let body_start = cell_start + gt_rel + 1;
                        let close_str = format!("</{cell_tag}>");
                        let Some(close_rel) = tr_lower[body_start..].find(&close_str) else {
                            break;
                        };
                        let cell_html = &tr_inner[body_start..body_start + close_rel];
                        let cell_text: String = parse_inline_html(cell_html)
                            .into_iter()
                            .map(|s| s.text)
                            .collect();
                        row.push(cell_text.trim().to_string());
                        scan = body_start + close_rel + close_str.len();
                    }
                    if !row.is_empty() {
                        rows.push(row);
                    }
                }
                if !rows.is_empty() {
                    let max_cols = rows.iter().map(Vec::len).max().unwrap_or(1);
                    for r in &mut rows {
                        r.resize(max_cols, String::new());
                    }
                    blocks.push(MdBlock::table(rows));
                }
            }
            "blockquote" => {
                let is_callout = extract_html_attr(&attrs, "data-callout")
                    .is_some_and(|v| v == "true" || v == "1");
                let spans = parse_inline_html(inner.trim());
                if is_callout {
                    let mut block = MdBlock::from_spans("callout", spans);
                    if let Some(emoji) = extract_html_attr(&attrs, "data-emoji") {
                        block.props.insert("emoji".to_string(), emoji);
                    }
                    if let Some(color) = extract_html_attr(&attrs, "data-color") {
                        block.props.insert("color".to_string(), color);
                    }
                    blocks.push(block);
                } else {
                    blocks.push(MdBlock::from_spans("quote", spans));
                }
            }
            _ => {
                let kind = if tag == "p" { "paragraph" } else { tag.as_str() };
                let spans = parse_inline_html(inner.trim());
                blocks.push(MdBlock::from_spans(kind, spans));
            }
        }
    }

    blocks
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn markdown_roundtrip_all_blocks_and_inline_marks() {
        let md = "\
# Heading 1

###### Heading 6

Paragraph with **bold**, *italic*, <u>underline</u>, ~~strike~~, `code`, and [link](https://example.com/a\\(1\\)).

- Bullet item
  - Nested bullet
1. First ordered
- [ ] Todo open
- [x] Todo done
> Quote line
> [!CALLOUT emoji=💡 color=1] Callout note

```rust
fn main() {}
```

---

| Col A | Col B |
| --- | --- |
| 1 | 2 |
";
        let blocks = parse_markdown(md);
        assert!(blocks.iter().any(|b| b.kind == "h1"));
        assert!(blocks.iter().any(|b| b.kind == "h6"));
        assert!(blocks.iter().any(|b| b.kind == "callout" && b.props.get("emoji").map(String::as_str) == Some("💡")));
        assert!(blocks.iter().any(|b| b.kind == "todo" && b.props.get("checked").map(String::as_str) == Some("true")));
        assert!(blocks.iter().any(|b| b.kind == "table"));

        let serialized = to_markdown(&blocks);
        let reparsed = parse_markdown(&serialized);
        assert_eq!(blocks.len(), reparsed.len());
        assert_eq!(blocks[2].spans, reparsed[2].spans);
    }

    #[test]
    fn html_roundtrip_and_xss_safety() {
        let blocks = parse_markdown("# Title\n\n**Bold** *Italic* <u>Under</u> ~~Strike~~ `Code` [Safe](https://example.com)\n\n- [x] Done\n> [!CALLOUT emoji=🔥] Hot\n> Quote\n\n```js\nconsole.log(1)\n```\n\n---\n\n| H1 | H2 |\n| --- | --- |\n| A | B |\n");
        let html = blocks_to_html(&blocks);
        assert!(html.contains("<h1>"));
        assert!(html.contains("<del>Strike</del>"));
        assert!(html.contains("<u>Under</u>"));
        assert!(html.contains(r#"data-callout="true""#));
        assert!(html.contains("<table>"));

        let parsed = parse_html(&format!("<script>alert(1)</script><p><a href=\"javascript:alert(1)\">bad</a></p>{html}"));
        assert!(parsed.iter().all(|b| b.spans.iter().all(|s| s.link() != Some("javascript:alert(1)"))));
        assert!(parsed.iter().any(|b| b.kind == "callout" && b.props.get("emoji").map(String::as_str) == Some("🔥")));
        assert!(parsed.iter().any(|b| b.kind == "todo" && b.props.get("checked").map(String::as_str) == Some("true")));
    }
}
