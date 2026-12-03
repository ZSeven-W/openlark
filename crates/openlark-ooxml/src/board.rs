//! Bidirectional Mermaid (`flowchart TD/LR` + `mindmap`), `.xmind` (`content.json` /
//! `content.xml` ZIP), and pure-Rust SVG renderer for OpenLark whiteboards.

use std::collections::{BTreeMap, HashMap, HashSet, VecDeque};
use std::fmt::Write as _;

use serde::{Deserialize, Serialize};

use crate::xml::{
    child, children, escape_xml, parse_xml_with_options, text_content, XmlElement, XmlParseOptions,
};
use crate::zip::{
    create_zip_with_options, crc32, list_zip, read_zip_entry, CompressionMode, ZipCreateOptions,
    ZipEntry, ZipEntryInput,
};
use crate::{CodecError, Result};

const MAX_XMIND_TOPICS: usize = 500;
const MAX_XMIND_DEPTH: usize = 32;
const MAX_XMIND_ENTRY_BYTES: usize = 4 * 1024 * 1024;
const ALLOWED_MIND_SIZES: [u32; 9] = [12, 14, 16, 18, 24, 36, 48, 72, 96];

/// Flowchart shape kinds.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum FlowShape {
    #[default]
    Rect,
    Round,
    Diamond,
    Ellipse,
    Terminator,
    Parallelogram,
    Document,
    Cylinder,
    Hexagon,
    Text,
    Triangle,
    Note,
    Sticky,
    Swimlane,
    SwimlaneV,
    Class,
    Actor,
    Lifeline,
    Image,
}

impl FlowShape {
    fn default_dims(self) -> (f64, f64) {
        match self {
            Self::Rect | Self::Round => (140.0, 60.0),
            Self::Terminator => (140.0, 52.0),
            Self::Diamond => (140.0, 90.0),
            Self::Parallelogram => (150.0, 60.0),
            Self::Ellipse => (120.0, 70.0),
            Self::Document => (140.0, 70.0),
            Self::Cylinder => (110.0, 80.0),
            Self::Hexagon => (150.0, 64.0),
            Self::Text => (120.0, 36.0),
            Self::Triangle => (100.0, 86.0),
            Self::Note => (140.0, 90.0),
            Self::Sticky => (180.0, 150.0),
            Self::Swimlane => (640.0, 160.0),
            Self::SwimlaneV => (220.0, 480.0),
            Self::Class => (180.0, 120.0),
            Self::Actor => (60.0, 96.0),
            Self::Lifeline => (120.0, 320.0),
            Self::Image => (240.0, 160.0),
        }
    }

    fn mermaid_wrap(self) -> (&'static str, &'static str) {
        match self {
            Self::Round => ("(", ")"),
            Self::Terminator => ("([", "])"),
            Self::Diamond => ("{", "}"),
            Self::Parallelogram => ("[/", "/]"),
            Self::Ellipse | Self::Actor => ("((", "))"),
            Self::Cylinder => ("[(", ")]"),
            Self::Hexagon => ("{{", "}}"),
            _ => ("[", "]"),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum FlowAlign {
    Left,
    #[default]
    Center,
    Right,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum FlowPort {
    Top,
    Right,
    Bottom,
    Left,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum FlowEdgeKind {
    #[default]
    Orthogonal,
    Straight,
    Curve,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum FlowArrow {
    #[default]
    End,
    Both,
    None,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum FlowDirection {
    #[default]
    #[serde(rename = "TD")]
    Td,
    #[serde(rename = "LR")]
    Lr,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Point2D {
    pub x: f64,
    pub y: f64,
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FlowNode {
    pub id: String,
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
    pub shape: FlowShape,
    pub text: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fill: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stroke: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub color: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub size: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub align: Option<FlowAlign>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rot: Option<f64>,
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FlowEdge {
    pub id: String,
    pub from: String,
    pub to: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub from_port: Option<FlowPort>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub to_port: Option<FlowPort>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kind: Option<FlowEdgeKind>,
    #[serde(default, skip_serializing_if = "is_false")]
    pub dashed: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub color: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub arrow: Option<FlowArrow>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mid: Option<f64>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub pts: Vec<Point2D>,
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct FlowStroke {
    pub id: String,
    pub points: Vec<Point2D>,
    pub color: String,
    pub width: f64,
    #[serde(default, skip_serializing_if = "is_false")]
    pub marker: bool,
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct MindTopic {
    pub id: String,
    pub parent: Option<String>,
    pub order: u32,
    pub text: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub x: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub y: Option<f64>,
}

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct MindStyle {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub shape: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub size: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub color: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MindPaint {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fill: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fill_opacity: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stroke: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub line: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub width: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub opacity: Option<u32>,
}

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct MindTextFormat {
    #[serde(default, skip_serializing_if = "is_false")]
    pub bold: bool,
    #[serde(default, skip_serializing_if = "is_false")]
    pub italic: bool,
    #[serde(default, skip_serializing_if = "is_false")]
    pub underline: bool,
    #[serde(default, skip_serializing_if = "is_false")]
    pub strike: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub highlight: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub align: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct MindDescriptionStyle {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub size: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub color: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub highlight: Option<String>,
}

/// Complete whiteboard / flowchart / mindmap graph model.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FlowGraph {
    #[serde(default)]
    pub nodes: Vec<FlowNode>,
    #[serde(default)]
    pub edges: Vec<FlowEdge>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub strokes: Vec<FlowStroke>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub mind: Vec<MindTopic>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub mind_collapsed: Vec<String>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub mind_styles: BTreeMap<String, MindStyle>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub mind_paints: BTreeMap<String, MindPaint>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub mind_text_formats: BTreeMap<String, MindTextFormat>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub mind_descriptions: BTreeMap<String, String>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub mind_description_styles: BTreeMap<String, MindDescriptionStyle>,
    #[serde(default)]
    pub theme: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub direction: Option<FlowDirection>,
}

fn is_false(b: &bool) -> bool {
    !*b
}

/// Options for [`from_mermaid`].
#[derive(Debug, Clone)]
pub struct FromMermaidOptions {
    pub theme: String,
    pub auto_layout: bool,
}

impl Default for FromMermaidOptions {
    fn default() -> Self {
        Self {
            theme: "feishu".to_string(),
            auto_layout: true,
        }
    }
}

/// Options for [`render_board_svg`].
#[derive(Debug, Clone)]
pub struct BoardSvgOptions {
    pub padding: f64,
    pub background: Option<String>,
}

impl Default for BoardSvgOptions {
    fn default() -> Self {
        Self {
            padding: 32.0,
            background: None,
        }
    }
}

/// Options for [`export_mindmap_to_xmind_with_options`].
#[derive(Debug, Clone, Default)]
pub struct XmindExportOptions {
    pub title: Option<String>,
    pub timestamp: Option<String>,
    pub compression: CompressionMode,
}

/// Options for [`parse_xmind_to_mindmap`].
#[derive(Debug, Clone)]
pub struct XmindImportOptions {
    pub start_x: f64,
    pub start_y: f64,
    pub existing_count: usize,
}

impl Default for XmindImportOptions {
    fn default() -> Self {
        Self {
            start_x: 160.0,
            start_y: 220.0,
            existing_count: 0,
        }
    }
}

/// Result of importing a `.xmind` file.
#[derive(Debug, Clone, PartialEq)]
pub struct XmindImportResult {
    pub mind: Vec<MindTopic>,
    pub mind_collapsed: Vec<String>,
    pub mind_styles: BTreeMap<String, MindStyle>,
    pub mind_paints: BTreeMap<String, MindPaint>,
    pub mind_text_formats: BTreeMap<String, MindTextFormat>,
    pub mind_descriptions: BTreeMap<String, String>,
    pub topic_count: usize,
    pub sheet_count: usize,
    pub warnings: Vec<String>,
}

// ---------- Mermaid parser & serializer ----------

fn is_cjk(ch: char) -> bool {
    let c = ch as u32;
    (0x3000..=0x9fff).contains(&c) || (0xff00..=0xffef).contains(&c)
}

fn measure_label(text: &str, min_w: f64) -> f64 {
    let longest = text
        .split('\n')
        .map(|line| {
            line.chars()
                .map(|c| if is_cjk(c) { 14.0 } else { 8.0 })
                .sum::<f64>()
        })
        .fold(0.0_f64, f64::max);
    (longest + 32.0).max(min_w).min(360.0)
}

fn clean_mermaid_label(raw: &str) -> String {
    let mut t = raw.trim();
    if (t.starts_with('"') && t.ends_with('"') && t.len() >= 2)
        || (t.starts_with('\'') && t.ends_with('\'') && t.len() >= 2)
    {
        t = &t[1..t.len() - 1];
    }
    t.replace("<br/>", "\n")
        .replace("<br />", "\n")
        .replace("<br>", "\n")
        .replace("<BR/>", "\n")
        .replace("<BR>", "\n")
        .trim()
        .to_string()
}

fn parse_node_token(token: &str) -> Option<(String, Option<FlowShape>, Option<String>)> {
    let trimmed = token.trim();
    if trimmed.is_empty() {
        return None;
    }
    let id_len = trimmed
        .bytes()
        .take_while(|b| b.is_ascii_alphanumeric() || *b == b'_' || *b == b'-')
        .count();
    if id_len == 0 {
        return None;
    }
    let id = trimmed[..id_len].to_string();
    let rest = trimmed[id_len..].trim();
    if rest.is_empty() {
        return Some((id, None, None));
    }

    let patterns: &[(&str, &str, FlowShape)] = &[
        ("([", "])", FlowShape::Terminator),
        ("((", "))", FlowShape::Ellipse),
        ("[(", ")]", FlowShape::Cylinder),
        ("{{", "}}", FlowShape::Hexagon),
        ("[/", "/]", FlowShape::Parallelogram),
        ("[\\", "\\]", FlowShape::Parallelogram),
        ("[", "]", FlowShape::Rect),
        ("(", ")", FlowShape::Round),
        ("{", "}", FlowShape::Diamond),
    ];
    for &(open, close, shape) in patterns {
        if rest.starts_with(open)
            && rest.ends_with(close)
            && rest.len() >= open.len() + close.len()
        {
            let inner = &rest[open.len()..rest.len() - close.len()];
            return Some((id, Some(shape), Some(clean_mermaid_label(inner))));
        }
    }
    Some((id, Some(FlowShape::Rect), Some(clean_mermaid_label(rest))))
}

fn parse_mindmap_mermaid(lines: &[&str], theme: &str) -> FlowGraph {
    let mut mind = Vec::new();
    let mut stack: Vec<(usize, String)> = Vec::new();
    let mut child_count: HashMap<String, u32> = HashMap::new();
    let mut seq = 1usize;

    for raw_line in lines {
        let trimmed = raw_line.trim();
        if trimmed.is_empty() || trimmed.starts_with("%%") {
            continue;
        }
        let indent = raw_line.len() - raw_line.trim_start().len();
        let label = if let Some((_, _, Some(txt))) = parse_node_token(trimmed) {
            txt
        } else if let Some(after_root) = trimmed.strip_prefix("root") {
            let inner = after_root
                .trim_start()
                .trim_start_matches(['(', '[', '{'])
                .trim_end_matches([')', ']', '}']);
            clean_mermaid_label(inner)
        } else {
            clean_mermaid_label(trimmed)
        };

        while let Some(&(top_indent, _)) = stack.last() {
            if top_indent >= indent {
                stack.pop();
            } else {
                break;
            }
        }

        let parent = stack.last().map(|(_, id)| id.clone());
        let id = format!("m{seq}");
        seq += 1;
        let parent_key = parent.as_deref().unwrap_or("__root__").to_string();
        let order = *child_count.get(&parent_key).unwrap_or(&0);
        child_count.insert(parent_key, order + 1);

        let topic = match parent {
            None => MindTopic {
                id: id.clone(),
                parent: None,
                order,
                text: label,
                x: Some(120.0),
                y: Some(120.0 + order as f64 * 160.0),
            },
            Some(p) => MindTopic {
                id: id.clone(),
                parent: Some(p),
                order,
                text: label,
                x: None,
                y: None,
            },
        };
        mind.push(topic);
        stack.push((indent, id));
    }

    FlowGraph {
        mind,
        theme: theme.to_string(),
        ..Default::default()
    }
}

fn split_mermaid_edge(line: &str) -> Option<(&str, &str, Option<&str>, &str)> {
    // Supported operators ordered longest-first
    let ops = [
        "<-.->", "<-->", "-.->", "-->", "-.-", "---", "==>",
    ];
    // First check inline `-- label -->` or `-. label .->`
    if let Some(op_start) = line.find(" -- ") {
        let after = &line[op_start + 4..];
        if let Some(arrow_pos) = after.find(" --> ") {
            let from_tok = line[..op_start].trim();
            let label = after[..arrow_pos].trim();
            let to_tok = after[arrow_pos + 5..].trim();
            return Some((from_tok, "-->", Some(label), to_tok));
        }
    }
    if let Some(op_start) = line.find(" -. ") {
        let after = &line[op_start + 4..];
        if let Some(arrow_pos) = after.find(" .-> ") {
            let from_tok = line[..op_start].trim();
            let label = after[..arrow_pos].trim();
            let to_tok = after[arrow_pos + 5..].trim();
            return Some((from_tok, "-.->", Some(label), to_tok));
        }
    }

    // Standard operators outside brackets/quotes (works with or without spaces, e.g. `A-->B` or `A --> B`)
    let mut bracket_depth: i32 = 0;
    let mut quote: Option<u8> = None;
    let bytes = line.as_bytes();
    let mut i = 0usize;
    let mut found: Option<(usize, &str)> = None;
    while i < bytes.len() {
        let b = bytes[i];
        if let Some(q) = quote {
            if b == q {
                quote = None;
            }
            i += 1;
            continue;
        }
        match b {
            b'"' | b'\'' => quote = Some(b),
            b'[' | b'(' | b'{' => bracket_depth += 1,
            b']' | b')' | b'}' => bracket_depth = (bracket_depth - 1).max(0),
            _ if bracket_depth == 0 => {
                if let Some(&op) = ops.iter().find(|&&op| line[i..].starts_with(op)) {
                    found = Some((i, op));
                    break;
                }
            }
            _ => {}
        }
        i += 1;
    }
    let (op_pos, op) = found?;
    let from_tok = line[..op_pos].trim();
    let mut rest = line[op_pos + op.len()..].trim_start();
    let mut pipe_label = None;
    if let Some(after_pipe) = rest.strip_prefix('|') {
        if let Some(end_pipe) = after_pipe.find('|') {
            pipe_label = Some(&after_pipe[..end_pipe]);
            rest = after_pipe[end_pipe + 1..].trim_start();
        }
    }
    if from_tok.is_empty() || rest.is_empty() {
        return None;
    }
    Some((from_tok, op, pipe_label, rest))
}

/// Parse Mermaid `flowchart TD/LR`, `graph ...`, or `mindmap` syntax into a [`FlowGraph`].
pub fn from_mermaid(code: &str, options: &FromMermaidOptions) -> FlowGraph {
    let norm = code.replace("\r\n", "\n").replace('\r', "\n");
    let raw_lines: Vec<&str> = norm.split('\n').collect();
    let non_empty: Vec<(usize, &str)> = raw_lines
        .iter()
        .enumerate()
        .filter_map(|(idx, &l)| {
            let t = l.trim();
            (!t.is_empty() && !t.starts_with("%%")).then_some((idx, l))
        })
        .collect();
    if non_empty.is_empty() {
        return FlowGraph {
            theme: options.theme.clone(),
            ..Default::default()
        };
    }

    let first = non_empty[0].1.trim();
    if first.eq_ignore_ascii_case("mindmap")
        || first.to_ascii_lowercase().starts_with("mindmap ")
    {
        return parse_mindmap_mermaid(&raw_lines[non_empty[0].0 + 1..], &options.theme);
    }

    let mut direction = FlowDirection::Td;
    let mut start_idx = 0usize;
    let first_lower = first.to_ascii_lowercase();
    if first_lower.starts_with("flowchart ") || first_lower.starts_with("graph ") {
        let dir_tok = first
            .split_whitespace()
            .nth(1)
            .unwrap_or("TD")
            .to_ascii_uppercase();
        direction = if dir_tok == "LR" || dir_tok == "RL" {
            FlowDirection::Lr
        } else {
            FlowDirection::Td
        };
        start_idx = 1;
    }

    let mut nodes: Vec<FlowNode> = Vec::new();
    let mut node_indices: HashMap<String, usize> = HashMap::new();
    let mut edges: Vec<FlowEdge> = Vec::new();
    let mut edge_seq = 1usize;

    let mut ensure_node = |token: &str| -> Option<String> {
        let (id, shape_opt, text_opt) = parse_node_token(token)?;
        if let Some(&idx) = node_indices.get(&id) {
            let n = &mut nodes[idx];
            if let Some(sh) = shape_opt {
                n.shape = sh;
            }
            if let Some(txt) = text_opt {
                n.text = txt;
                let (min_w, _) = n.shape.default_dims();
                n.w = measure_label(&n.text, min_w);
            }
            return Some(n.id.clone());
        }
        let shape = shape_opt.unwrap_or(FlowShape::Rect);
        let (min_w, h) = shape.default_dims();
        let text = text_opt.unwrap_or_else(|| id.clone());
        let w = measure_label(&text, min_w);
        let idx = nodes.len();
        nodes.push(FlowNode {
            id: id.clone(),
            shape,
            text,
            x: 40.0 + idx as f64 * 180.0,
            y: 40.0,
            w,
            h,
            ..Default::default()
        });
        node_indices.insert(id.clone(), idx);
        Some(id)
    };

    for &(_, raw_line) in &non_empty[start_idx..] {
        let line = raw_line.trim().trim_end_matches(';');
        let lower = line.to_ascii_lowercase();
        if ["subgraph", "end", "classdef", "class", "style", "linkstyle"]
            .iter()
            .any(|kw| lower == *kw || lower.starts_with(&format!("{kw} ")))
        {
            continue;
        }
        if let Some((from_tok, op, label_raw, to_tok)) = split_mermaid_edge(line) {
            if let (Some(from_id), Some(to_id)) = (ensure_node(from_tok), ensure_node(to_tok)) {
                let dashed = op.contains('.');
                let arrow = if op.starts_with('<') && op.ends_with('>') {
                    FlowArrow::Both
                } else if op.ends_with('>') {
                    FlowArrow::End
                } else {
                    FlowArrow::None
                };
                let label = label_raw
                    .map(clean_mermaid_label)
                    .filter(|s| !s.is_empty());
                edges.push(FlowEdge {
                    id: format!("e{edge_seq}"),
                    from: from_id,
                    to: to_id,
                    label,
                    dashed,
                    arrow: (arrow != FlowArrow::End).then_some(arrow),
                    ..Default::default()
                });
                edge_seq += 1;
            }
            continue;
        }
        ensure_node(line);
    }

    let mut graph = FlowGraph {
        nodes,
        edges,
        theme: options.theme.clone(),
        direction: Some(direction),
        ..Default::default()
    };
    if options.auto_layout && !graph.nodes.is_empty() {
        graph = auto_layout(graph, direction);
    }
    graph
}

/// Layered auto-layout for flowcharts (`TD` or `LR`).
pub fn auto_layout(mut graph: FlowGraph, direction: FlowDirection) -> FlowGraph {
    if graph.nodes.is_empty() {
        return graph;
    }
    let gap_x = 60.0;
    let gap_y = 70.0;
    let ids: Vec<String> = graph.nodes.iter().map(|n| n.id.clone()).collect();
    let mut adj: HashMap<&str, Vec<&FlowEdge>> =
        ids.iter().map(|id| (id.as_str(), Vec::new())).collect();
    for e in &graph.edges {
        if let Some(list) = adj.get_mut(e.from.as_str()) {
            list.push(e);
        }
    }

    // DFS to break cycles
    let mut state: HashMap<&str, u8> = HashMap::new();
    let mut forward: Vec<&FlowEdge> = Vec::new();
    fn dfs<'a>(
        id: &'a str,
        adj: &HashMap<&'a str, Vec<&'a FlowEdge>>,
        state: &mut HashMap<&'a str, u8>,
        forward: &mut Vec<&'a FlowEdge>,
    ) {
        state.insert(id, 1);
        if let Some(list) = adj.get(id) {
            for &e in list {
                if !adj.contains_key(e.to.as_str()) || e.to == id {
                    continue;
                }
                let st = *state.get(e.to.as_str()).unwrap_or(&0);
                if st == 1 {
                    continue;
                }
                forward.push(e);
                if st == 0 {
                    dfs(&e.to, adj, state, forward);
                }
            }
        }
        state.insert(id, 2);
    }
    for id in &ids {
        if *state.get(id.as_str()).unwrap_or(&0) == 0 {
            dfs(id, &adj, &mut state, &mut forward);
        }
    }

    let mut out: HashMap<&str, Vec<&str>> =
        ids.iter().map(|id| (id.as_str(), Vec::new())).collect();
    let mut indeg: HashMap<&str, usize> = ids.iter().map(|id| (id.as_str(), 0)).collect();
    for e in &forward {
        out.get_mut(e.from.as_str()).unwrap().push(e.to.as_str());
        *indeg.get_mut(e.to.as_str()).unwrap() += 1;
    }

    let mut rank: HashMap<&str, usize> = HashMap::new();
    let mut queue: VecDeque<&str> = VecDeque::new();
    for id in &ids {
        if indeg[id.as_str()] == 0 {
            rank.insert(id.as_str(), 0);
            queue.push_back(id.as_str());
        }
    }
    let mut remaining = indeg;
    while let Some(id) = queue.pop_front() {
        let r = rank[id];
        for &to in &out[id] {
            let entry = rank.entry(to).or_insert(0);
            *entry = (*entry).max(r + 1);
            let rem = remaining.get_mut(to).unwrap();
            *rem -= 1;
            if *rem == 0 {
                queue.push_back(to);
            }
        }
    }

    let max_rank = rank.values().copied().max().unwrap_or(0);
    let mut layers: Vec<Vec<String>> = vec![Vec::new(); max_rank + 1];
    for id in &ids {
        let r = *rank.get(id.as_str()).unwrap_or(&0);
        layers[r].push(id.clone());
    }

    let by_id: HashMap<String, &FlowNode> =
        graph.nodes.iter().map(|n| (n.id.clone(), n)).collect();
    let mut pos: HashMap<String, f64> = HashMap::new();
    let mut placed: HashMap<String, (f64, f64)> = HashMap::new();
    let mut offset = 0.0;

    for layer in &mut layers {
        if layer.is_empty() {
            continue;
        }
        layer.sort_by(|a, b| {
            let avg_p = |id: &str| -> f64 {
                let ps: Vec<f64> = forward
                    .iter()
                    .filter(|e| e.to == id)
                    .filter_map(|e| pos.get(&e.from).copied())
                    .collect();
                if ps.is_empty() {
                    0.0
                } else {
                    ps.iter().sum::<f64>() / ps.len() as f64
                }
            };
            avg_p(a)
                .partial_cmp(&avg_p(b))
                .unwrap_or(std::cmp::Ordering::Equal)
        });
        let sizes: Vec<f64> = layer
            .iter()
            .map(|id| {
                let n = by_id[id];
                if direction == FlowDirection::Td {
                    n.w
                } else {
                    n.h
                }
            })
            .collect();
        let total = sizes.iter().sum::<f64>() + gap_x * (layer.len() as f64 - 1.0);
        let mut cursor = -total / 2.0;
        let depth = layer
            .iter()
            .map(|id| {
                let n = by_id[id];
                if direction == FlowDirection::Td {
                    n.h
                } else {
                    n.w
                }
            })
            .fold(0.0_f64, f64::max);

        for (i, id) in layer.iter().enumerate() {
            pos.insert(id.clone(), cursor + sizes[i] / 2.0);
            let n = by_id[id];
            let along = offset
                + (depth
                    - if direction == FlowDirection::Td {
                        n.h
                    } else {
                        n.w
                    })
                    / 2.0;
            let coord = if direction == FlowDirection::Td {
                (cursor, along)
            } else {
                (along, cursor)
            };
            placed.insert(id.clone(), coord);
            cursor += sizes[i] + gap_x;
        }
        offset += depth + gap_y;
    }

    let min_x = placed
        .values()
        .map(|(x, _)| *x)
        .fold(f64::INFINITY, f64::min);
    let min_y = placed
        .values()
        .map(|(_, y)| *y)
        .fold(f64::INFINITY, f64::min);
    let ox = if min_x.is_finite() { min_x } else { 0.0 };
    let oy = if min_y.is_finite() { min_y } else { 0.0 };

    for n in &mut graph.nodes {
        if let Some(&(x, y)) = placed.get(&n.id) {
            n.x = (x - ox + 40.0).round();
            n.y = (y - oy + 40.0).round();
        }
    }
    for e in &mut graph.edges {
        e.from_port = None;
        e.to_port = None;
        e.mid = None;
        e.pts.clear();
    }
    graph
}

/// Serialize a [`FlowGraph`] back to Mermaid (`flowchart TD/LR` or `mindmap`).
pub fn to_mermaid(graph: &FlowGraph) -> String {
    let q = |s: &str| -> String { format!(r#""{}""#, s.replace('"', "'").replace('\n', "<br/>")) };

    if graph.nodes.is_empty() && !graph.mind.is_empty() {
        let mut lines = vec!["mindmap".to_string()];
        let mut by_parent: HashMap<Option<&str>, Vec<&MindTopic>> = HashMap::new();
        for t in &graph.mind {
            by_parent.entry(t.parent.as_deref()).or_default().push(t);
        }
        for group in by_parent.values_mut() {
            group.sort_by(|a, b| a.order.cmp(&b.order).then_with(|| a.id.cmp(&b.id)));
        }
        fn walk_mind(
            topic: &MindTopic,
            depth: usize,
            by_parent: &HashMap<Option<&str>, Vec<&MindTopic>>,
            lines: &mut Vec<String>,
            q: &dyn Fn(&str) -> String,
        ) {
            let pad = "  ".repeat(depth + 1);
            if depth == 0 {
                lines.push(format!("{pad}root(({}))", topic.text.replace('\n', " ")));
            } else {
                lines.push(format!("{pad}{}[{}]", topic.id, q(&topic.text)));
            }
            if let Some(kids) = by_parent.get(&Some(topic.id.as_str())) {
                for k in kids {
                    walk_mind(k, depth + 1, by_parent, lines, q);
                }
            }
        }
        if let Some(roots) = by_parent.get(&None) {
            for r in roots {
                walk_mind(r, 0, &by_parent, &mut lines, &q);
            }
        }
        return lines.join("\n");
    }

    let dir = match graph.direction.unwrap_or(FlowDirection::Td) {
        FlowDirection::Td => "TD",
        FlowDirection::Lr => "LR",
    };
    let mut lines = vec![format!("flowchart {dir}")];
    let ids: HashMap<&str, String> = graph
        .nodes
        .iter()
        .enumerate()
        .map(|(i, n)| (n.id.as_str(), format!("N{}", i + 1)))
        .collect();
    for n in &graph.nodes {
        let (a, b) = n.shape.mermaid_wrap();
        let label = if n.text.is_empty() {
            if n.shape == FlowShape::Image {
                "图片"
            } else {
                " "
            }
        } else {
            n.text.as_str()
        };
        lines.push(format!("  {}{a}{}{b}", ids[n.id.as_str()], q(label)));
    }
    let mind_ids: HashMap<&str, String> = graph
        .mind
        .iter()
        .enumerate()
        .map(|(i, t)| (t.id.as_str(), format!("M{}", i + 1)))
        .collect();
    for t in &graph.mind {
        let txt = if t.text.is_empty() { " " } else { t.text.as_str() };
        lines.push(format!("  {}[{}]", mind_ids[t.id.as_str()], q(txt)));
    }
    for t in &graph.mind {
        if let Some(ref p) = t.parent {
            if let (Some(pid), Some(tid)) = (mind_ids.get(p.as_str()), mind_ids.get(t.id.as_str()))
            {
                lines.push(format!("  {pid} --- {tid}"));
            }
        }
    }
    for e in &graph.edges {
        let (Some(from_id), Some(to_id)) = (ids.get(e.from.as_str()), ids.get(e.to.as_str()))
        else {
            continue;
        };
        let arrow = match (e.arrow.unwrap_or(FlowArrow::End), e.dashed) {
            (FlowArrow::None, true) => "-.-",
            (FlowArrow::None, false) => "---",
            (FlowArrow::Both, true) => "<-.->",
            (FlowArrow::Both, false) => "<-->",
            (FlowArrow::End, true) => "-.->",
            (FlowArrow::End, false) => "-->",
        };
        let lbl = match &e.label {
            Some(l) if !l.is_empty() => format!("|{}|", q(l)),
            _ => String::new(),
        };
        lines.push(format!("  {from_id} {arrow}{lbl} {to_id}"));
    }
    lines.join("\n")
}

// ---------- XMind codec (.xmind ZEN JSON & XMind 8 XML) ----------

#[derive(Debug, Serialize, Deserialize)]
struct XmindJsonTopic {
    id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    class: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    title: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    branch: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    notes: Option<XmindNotes>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    style: Option<XmindJsonStyle>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    children: Option<XmindChildren>,
}

#[derive(Debug, Serialize, Deserialize)]
struct XmindNotes {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    plain: Option<XmindPlainNote>,
}

#[derive(Debug, Serialize, Deserialize)]
struct XmindPlainNote {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    content: Option<String>,
}

#[derive(Debug, Serialize, Deserialize)]
struct XmindJsonStyle {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    id: Option<String>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    properties: BTreeMap<String, String>,
}

#[derive(Debug, Serialize, Deserialize)]
struct XmindChildren {
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    attached: Vec<XmindJsonTopic>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    detached: Vec<XmindJsonTopic>,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct XmindJsonSheet {
    id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    class: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    title: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    root_topic: Option<XmindJsonTopic>,
}

fn normalize_xmind_hex(raw: Option<&str>) -> Option<String> {
    let trimmed = raw?.trim();
    let hex = trimmed.strip_prefix('#')?;
    if !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    if hex.len() == 6 {
        Some(format!("#{}", hex.to_ascii_lowercase()))
    } else if hex.len() == 3 {
        let mut out = String::from("#");
        for c in hex.chars() {
            let lc = c.to_ascii_lowercase();
            out.push(lc);
            out.push(lc);
        }
        Some(out)
    } else {
        None
    }
}

fn nearest_mind_size(pt: f64) -> u32 {
    ALLOWED_MIND_SIZES
        .iter()
        .copied()
        .min_by(|a, b| {
            let da = (pt - *a as f64).abs();
            let db = (pt - *b as f64).abs();
            da.partial_cmp(&db).unwrap_or(std::cmp::Ordering::Equal)
        })
        .unwrap_or(14)
}

/// Export OpenLark Mind Map topics into an XMind ZEN `.xmind` ZIP archive.
pub fn export_mindmap_to_xmind(graph: &FlowGraph) -> Result<Vec<u8>> {
    export_mindmap_to_xmind_with_options(graph, &XmindExportOptions::default())
}

/// Export OpenLark Mind Map topics into an XMind ZEN `.xmind` ZIP archive with options.
pub fn export_mindmap_to_xmind_with_options(
    graph: &FlowGraph,
    options: &XmindExportOptions,
) -> Result<Vec<u8>> {
    let mut roots: Vec<&MindTopic> = graph.mind.iter().filter(|t| t.parent.is_none()).collect();
    roots.sort_by(|a, b| a.order.cmp(&b.order).then_with(|| a.id.cmp(&b.id)));
    if roots.is_empty() {
        return Err(CodecError::Board(
            "no mindmap root topics to export".to_string(),
        ));
    }

    let collapsed_set: HashSet<&str> = graph.mind_collapsed.iter().map(String::as_str).collect();
    let mut by_parent: HashMap<&str, Vec<&MindTopic>> = HashMap::new();
    for t in &graph.mind {
        if let Some(ref p) = t.parent {
            by_parent.entry(p.as_str()).or_default().push(t);
        }
    }
    for group in by_parent.values_mut() {
        group.sort_by(|a, b| a.order.cmp(&b.order).then_with(|| a.id.cmp(&b.id)));
    }

    fn serialize_topic<'a>(
        topic: &'a MindTopic,
        graph: &FlowGraph,
        by_parent: &HashMap<&str, Vec<&'a MindTopic>>,
        collapsed_set: &HashSet<&str>,
        seen: &mut HashSet<&'a str>,
    ) -> XmindJsonTopic {
        seen.insert(topic.id.as_str());
        let mut props = BTreeMap::new();
        if let Some(style) = graph.mind_styles.get(&topic.id) {
            match style.shape.as_deref() {
                Some("oval") => {
                    props.insert(
                        "shape-class".to_string(),
                        "org.xmind.topicShape.ellipse".to_string(),
                    );
                }
                Some("rect") => {
                    props.insert(
                        "shape-class".to_string(),
                        "org.xmind.topicShape.roundedRect".to_string(),
                    );
                }
                Some("text") => {
                    props.insert(
                        "shape-class".to_string(),
                        "org.xmind.topicShape.underline".to_string(),
                    );
                }
                _ => {}
            }
            if let Some(sz) = style.size {
                props.insert("fo:font-size".to_string(), format!("{sz}pt"));
            }
            if let Some(ref c) = style.color {
                props.insert("fo:color".to_string(), c.clone());
            }
        }
        if let Some(paint) = graph.mind_paints.get(&topic.id) {
            if let Some(ref fill) = paint.fill {
                if fill != "none" {
                    props.insert("svg:fill".to_string(), fill.clone());
                }
            }
            if let Some(ref stroke) = paint.stroke {
                props.insert("border-line-color".to_string(), stroke.clone());
                props.insert("line-color".to_string(), stroke.clone());
            }
            if let Some(w) = paint.width {
                props.insert("line-width".to_string(), format!("{w}pt"));
            }
        }
        if let Some(fmt) = graph.mind_text_formats.get(&topic.id) {
            if fmt.bold {
                props.insert("fo:font-weight".to_string(), "bold".to_string());
            }
            if fmt.italic {
                props.insert("fo:font-style".to_string(), "italic".to_string());
            }
            match (fmt.underline, fmt.strike) {
                (true, true) => {
                    props.insert(
                        "fo:text-decoration".to_string(),
                        "underline line-through".to_string(),
                    );
                }
                (true, false) => {
                    props.insert("fo:text-decoration".to_string(), "underline".to_string());
                }
                (false, true) => {
                    props.insert("fo:text-decoration".to_string(), "line-through".to_string());
                }
                (false, false) => {}
            }
            if let Some(ref align) = fmt.align {
                props.insert("fo:text-align".to_string(), align.clone());
            }
        }

        let mut kids = Vec::new();
        if let Some(list) = by_parent.get(topic.id.as_str()) {
            for &k in list {
                if !seen.contains(k.id.as_str()) {
                    kids.push(serialize_topic(k, graph, by_parent, collapsed_set, seen));
                }
            }
        }

        let branch = (collapsed_set.contains(topic.id.as_str()) && !kids.is_empty())
            .then(|| "folded".to_string());
        let notes = graph
            .mind_descriptions
            .get(&topic.id)
            .filter(|d| !d.trim().is_empty())
            .map(|d| XmindNotes {
                plain: Some(XmindPlainNote {
                    content: Some(d.clone()),
                }),
            });
        let style = (!props.is_empty()).then(|| XmindJsonStyle {
            id: Some(format!("st-{}", topic.id)),
            properties: props,
        });
        let children = (!kids.is_empty()).then(|| XmindChildren {
            attached: kids,
            detached: Vec::new(),
        });

        XmindJsonTopic {
            id: topic.id.clone(),
            class: Some("topic".to_string()),
            title: Some(topic.text.clone()),
            branch,
            notes,
            style,
            children,
        }
    }

    let sheets: Vec<XmindJsonSheet> = roots
        .iter()
        .enumerate()
        .map(|(idx, root)| {
            let mut seen = HashSet::new();
            let title = if !root.text.trim().is_empty() {
                root.text.trim().to_string()
            } else {
                options
                    .title
                    .as_deref()
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(ToString::to_string)
                    .unwrap_or_else(|| format!("画布 {}", idx + 1))
            };
            XmindJsonSheet {
                id: format!("sheet-{}", idx + 1),
                class: Some("sheet".to_string()),
                title: Some(title),
                root_topic: Some(serialize_topic(
                    root,
                    graph,
                    &by_parent,
                    &collapsed_set,
                    &mut seen,
                )),
            }
        })
        .collect();

    let created_at = options
        .timestamp
        .as_deref()
        .unwrap_or("2026-01-01T00:00:00Z");
    let metadata = serde_json::json!({
        "creator": { "name": "OpenLark", "version": "1.0.0" },
        "dataStructureVersion": "2",
        "activeSheetId": sheets[0].id,
        "createdAt": created_at,
    });
    let manifest = serde_json::json!({
        "file-entries": {
            "content.json": {},
            "metadata.json": {},
        }
    });
    let manifest_xml = concat!(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="no"?>"#,
        r#"<manifest xmlns="urn:xmind:xmap:xmlns:manifest:1.0">"#,
        r#"<file-entry full-path="content.json" media-type="application/json"/>"#,
        r#"<file-entry full-path="metadata.json" media-type="application/json"/>"#,
        r#"<file-entry full-path="manifest.json" media-type="application/json"/>"#,
        r#"</manifest>"#,
    );

    let entries = vec![
        ZipEntryInput::new("content.json", serde_json::to_vec_pretty(&sheets)?),
        ZipEntryInput::new("metadata.json", serde_json::to_vec_pretty(&metadata)?),
        ZipEntryInput::new("manifest.json", serde_json::to_vec_pretty(&manifest)?),
        ZipEntryInput::new("META-INF/manifest.xml", manifest_xml.as_bytes().to_vec()),
    ];

    create_zip_with_options(
        &entries,
        ZipCreateOptions {
            compression: options.compression,
            ..Default::default()
        },
    )
}

struct RawParsedTopic {
    title: String,
    notes: Option<String>,
    folded: bool,
    style: Option<MindStyle>,
    paint: Option<MindPaint>,
    text_format: Option<MindTextFormat>,
    children: Vec<RawParsedTopic>,
}

fn convert_xmind_json_topic(raw: XmindJsonTopic) -> RawParsedTopic {
    let title = raw
        .title
        .unwrap_or_default()
        .replace('\0', "")
        .trim()
        .chars()
        .take(500)
        .collect::<String>();
    let title = if title.is_empty() {
        "主题".to_string()
    } else {
        title
    };
    let notes = raw
        .notes
        .and_then(|n| n.plain)
        .and_then(|p| p.content)
        .map(|s| s.replace('\0', "").replace("\r\n", "\n").trim().chars().take(2000).collect::<String>())
        .filter(|s| !s.is_empty());
    let folded = raw.branch.as_deref() == Some("folded");

    let mut style = MindStyle::default();
    let mut paint = MindPaint::default();
    let mut fmt = MindTextFormat::default();
    let mut has_style = false;
    let mut has_paint = false;
    let mut has_fmt = false;

    if let Some(st) = raw.style {
        let p = st.properties;
        if let Some(cls) = p.get("shape-class") {
            let sh = if cls.contains("ellipse") || cls.contains("circle") || cls.contains("oval") {
                Some("oval")
            } else if cls.contains("underline") || cls.contains("none") {
                Some("text")
            } else if cls.contains("Rect") || cls.contains("rect") || cls.contains("diamond") {
                Some("rect")
            } else {
                None
            };
            if let Some(s) = sh {
                style.shape = Some(s.to_string());
                has_style = true;
            }
        }
        if let Some(fs) = p.get("fo:font-size") {
            let num_str = fs.trim_end_matches("pt").trim();
            if let Ok(pt) = num_str.parse::<f64>() {
                if pt.is_finite() && (8.0..=120.0).contains(&pt) {
                    style.size = Some(nearest_mind_size(pt));
                    has_style = true;
                }
            }
        }
        if let Some(c) = normalize_xmind_hex(p.get("fo:color").map(String::as_str)) {
            style.color = Some(c);
            has_style = true;
        }
        if let Some(fill) = normalize_xmind_hex(p.get("svg:fill").map(String::as_str)) {
            paint.fill = Some(fill);
            has_paint = true;
        }
        if let Some(stroke) = normalize_xmind_hex(
            p.get("border-line-color")
                .or_else(|| p.get("line-color"))
                .map(String::as_str),
        ) {
            paint.stroke = Some(stroke);
            has_paint = true;
        }
        if let Some(lw) = p.get("line-width") {
            if let Ok(w) = lw.trim_end_matches("pt").trim().parse::<f64>() {
                let wr = w.round() as u32;
                if (1..=4).contains(&wr) {
                    paint.width = Some(wr);
                    has_paint = true;
                }
            }
        }
        if let Some(fw) = p.get("fo:font-weight") {
            if fw == "bold" || fw.parse::<u32>().unwrap_or(0) >= 600 {
                fmt.bold = true;
                has_fmt = true;
            }
        }
        if p.get("fo:font-style").map(String::as_str) == Some("italic") {
            fmt.italic = true;
            has_fmt = true;
        }
        if let Some(td) = p.get("fo:text-decoration") {
            if td.contains("underline") {
                fmt.underline = true;
                has_fmt = true;
            }
            if td.contains("line-through") {
                fmt.strike = true;
                has_fmt = true;
            }
        }
        if let Some(align) = p.get("fo:text-align") {
            if matches!(align.as_str(), "left" | "center" | "right") {
                fmt.align = Some(align.clone());
                has_fmt = true;
            }
        }
    }

    let kids = raw
        .children
        .map(|c| {
            c.attached
                .into_iter()
                .chain(c.detached)
                .map(convert_xmind_json_topic)
                .collect()
        })
        .unwrap_or_default();

    RawParsedTopic {
        title,
        notes,
        folded,
        style: has_style.then_some(style),
        paint: has_paint.then_some(paint),
        text_format: has_fmt.then_some(fmt),
        children: kids,
    }
}

fn convert_xmind_xml_topic(el: &XmlElement) -> RawParsedTopic {
    let title = child(Some(el), "title")
        .map(text_content)
        .unwrap_or_default()
        .replace('\0', "")
        .trim()
        .chars()
        .take(500)
        .collect::<String>();
    let title = if title.is_empty() {
        "主题".to_string()
    } else {
        title
    };
    let notes = child(child(Some(el), "notes"), "plain")
        .map(text_content)
        .map(|s| s.replace('\0', "").replace("\r\n", "\n").trim().chars().take(2000).collect::<String>())
        .filter(|s| !s.is_empty());
    let folded = el.attr("branch") == Some("folded");
    let mut kids = Vec::new();
    if let Some(children_el) = child(Some(el), "children") {
        for topics_group in children(Some(children_el), Some("topics")) {
            for topic_el in children(Some(topics_group), Some("topic")) {
                kids.push(convert_xmind_xml_topic(topic_el));
            }
        }
    }
    RawParsedTopic {
        title,
        notes,
        folded,
        style: None,
        paint: None,
        text_format: None,
        children: kids,
    }
}

/// Parse a `.xmind` archive (`content.json` or legacy `content.xml`) into mindmap data.
pub fn parse_xmind_to_mindmap(
    bytes: &[u8],
    options: &XmindImportOptions,
) -> Result<XmindImportResult> {
    let entries = list_zip(bytes)?;
    let by_name: HashMap<String, ZipEntry> = entries
        .into_iter()
        .map(|e| (e.name.replace('\\', "/"), e))
        .collect();

    let mut roots = Vec::new();
    if let Some(json_entry) = by_name.get("content.json") {
        let raw = read_zip_entry(bytes, json_entry, MAX_XMIND_ENTRY_BYTES)?;
        let val: serde_json::Value = serde_json::from_slice(&raw)?;
        let sheet_vals = match val {
            serde_json::Value::Array(arr) => arr,
            obj @ serde_json::Value::Object(_) => vec![obj],
            _ => return Err(CodecError::Board("invalid XMind content.json".to_string())),
        };
        for sv in sheet_vals {
            if let Ok(sheet) = serde_json::from_value::<XmindJsonSheet>(sv) {
                if let Some(root) = sheet.root_topic {
                    roots.push(convert_xmind_json_topic(root));
                }
            }
        }
    } else if let Some(xml_entry) = by_name.get("content.xml") {
        let raw = read_zip_entry(bytes, xml_entry, MAX_XMIND_ENTRY_BYTES)?;
        let src = std::str::from_utf8(&raw)?;
        let root_el = parse_xml_with_options(
            src,
            XmlParseOptions {
                max_nodes: 50_000,
                max_depth: 512,
            },
        )?;
        for sheet_el in children(Some(&root_el), Some("sheet")) {
            if let Some(topic_el) = child(Some(sheet_el), "topic") {
                roots.push(convert_xmind_xml_topic(topic_el));
            }
        }
    } else {
        return Err(CodecError::Board(
            "missing content.json or content.xml in .xmind archive".to_string(),
        ));
    }

    if roots.is_empty() {
        return Err(CodecError::Board(
            "no mindmap topics found in .xmind archive".to_string(),
        ));
    }

    let max_allowed = MAX_XMIND_TOPICS.saturating_sub(options.existing_count);
    if max_allowed == 0 {
        return Err(CodecError::Board("mindmap topic limit reached".to_string()));
    }

    let prefix = format!("{:05x}", crc32(bytes) & 0xfffff);
    let mut seq = 0usize;
    let mut truncated_topics = false;
    let mut truncated_depth = false;

    let mut mind = Vec::new();
    let mut mind_collapsed = Vec::new();
    let mut mind_styles = BTreeMap::new();
    let mut mind_paints = BTreeMap::new();
    let mut mind_text_formats = BTreeMap::new();
    let mut mind_descriptions = BTreeMap::new();

    fn count_leaves(node: &RawParsedTopic) -> usize {
        if node.children.is_empty() {
            1
        } else {
            node.children.iter().map(count_leaves).sum()
        }
    }

    struct VisitCtx<'a> {
        prefix: &'a str,
        seq: &'a mut usize,
        max_allowed: usize,
        truncated_topics: &'a mut bool,
        truncated_depth: &'a mut bool,
        mind: &'a mut Vec<MindTopic>,
        mind_collapsed: &'a mut Vec<String>,
        mind_styles: &'a mut BTreeMap<String, MindStyle>,
        mind_paints: &'a mut BTreeMap<String, MindPaint>,
        mind_text_formats: &'a mut BTreeMap<String, MindTextFormat>,
        mind_descriptions: &'a mut BTreeMap<String, String>,
    }

    fn visit(
        node: RawParsedTopic,
        parent_id: Option<String>,
        order: u32,
        depth: usize,
        root_pos: Option<(f64, f64)>,
        ctx: &mut VisitCtx<'_>,
    ) {
        if ctx.mind.len() >= ctx.max_allowed {
            *ctx.truncated_topics = true;
            return;
        }
        if depth > MAX_XMIND_DEPTH {
            *ctx.truncated_depth = true;
            return;
        }
        *ctx.seq += 1;
        let id = format!("xm{}_{}", ctx.prefix, *ctx.seq);
        ctx.mind.push(MindTopic {
            id: id.clone(),
            parent: parent_id.clone(),
            order,
            text: node.title,
            x: if parent_id.is_none() {
                root_pos.map(|p| p.0)
            } else {
                None
            },
            y: if parent_id.is_none() {
                root_pos.map(|p| p.1)
            } else {
                None
            },
        });
        if let Some(n) = node.notes {
            ctx.mind_descriptions.insert(id.clone(), n);
        }
        if let Some(s) = node.style {
            ctx.mind_styles.insert(id.clone(), s);
        }
        if let Some(p) = node.paint {
            ctx.mind_paints.insert(id.clone(), p);
        }
        if let Some(f) = node.text_format {
            ctx.mind_text_formats.insert(id.clone(), f);
        }

        let added_start = ctx.mind.len();
        for (idx, kid) in node.children.into_iter().enumerate() {
            visit(
                kid,
                Some(id.clone()),
                ((idx + 1) * 1000) as u32,
                depth + 1,
                None,
                ctx,
            );
        }
        if node.folded && ctx.mind.len() > added_start {
            ctx.mind_collapsed.push(id);
        }
    }

    let start_x = options.start_x.round().clamp(-18_000.0, 18_000.0);
    let mut cursor_y = options.start_y.round().clamp(-18_000.0, 18_000.0);
    let sheet_count = roots.len();

    let mut ctx = VisitCtx {
        prefix: &prefix,
        seq: &mut seq,
        max_allowed,
        truncated_topics: &mut truncated_topics,
        truncated_depth: &mut truncated_depth,
        mind: &mut mind,
        mind_collapsed: &mut mind_collapsed,
        mind_styles: &mut mind_styles,
        mind_paints: &mut mind_paints,
        mind_text_formats: &mut mind_text_formats,
        mind_descriptions: &mut mind_descriptions,
    };

    for (idx, root) in roots.into_iter().enumerate() {
        if ctx.mind.len() >= ctx.max_allowed {
            *ctx.truncated_topics = true;
            break;
        }
        let leaves = count_leaves(&root).max(1);
        let root_y = cursor_y.clamp(-18_000.0, 18_000.0);
        visit(
            root,
            None,
            ((idx + 1) * 1000) as u32,
            0,
            Some((start_x, root_y)),
            &mut ctx,
        );
        cursor_y += (leaves as f64 * 56.0 + 80.0).max(220.0);
    }

    let mut warnings = Vec::new();
    if truncated_topics {
        warnings.push(format!("truncated topics to {MAX_XMIND_TOPICS}"));
    }
    if truncated_depth {
        warnings.push(format!("truncated nesting deeper than {MAX_XMIND_DEPTH}"));
    }

    let topic_count = mind.len();
    Ok(XmindImportResult {
        mind,
        mind_collapsed,
        mind_styles,
        mind_paints,
        mind_text_formats,
        mind_descriptions,
        topic_count,
        sheet_count,
        warnings,
    })
}

// ---------- Pure-Rust SVG flowchart/mindmap renderer ----------

struct BoardTheme {
    fill: &'static str,
    stroke: &'static str,
    text: &'static str,
    edge: &'static str,
    canvas: &'static str,
    font: &'static str,
    radius: f64,
    stroke_width: f64,
}

fn board_theme_of(id: &str) -> BoardTheme {
    match id {
        "classic" => BoardTheme {
            fill: "#E1EAFF",
            stroke: "#3370FF",
            text: "#1F2329",
            edge: "#646A73",
            canvas: "#FFFFFF",
            font: "PingFang SC, Microsoft YaHei, sans-serif",
            radius: 8.0,
            stroke_width: 1.5,
        },
        "minimal" => BoardTheme {
            fill: "#FFFFFF",
            stroke: "#1F2329",
            text: "#1F2329",
            edge: "#1F2329",
            canvas: "#FFFFFF",
            font: "PingFang SC, Microsoft YaHei, sans-serif",
            radius: 2.0,
            stroke_width: 1.5,
        },
        "dark" => BoardTheme {
            fill: "#2A2F3A",
            stroke: "#6E9BFF",
            text: "#E8EAED",
            edge: "#9AA4B2",
            canvas: "#1B1E25",
            font: "PingFang SC, Microsoft YaHei, sans-serif",
            radius: 8.0,
            stroke_width: 1.5,
        },
        _ => BoardTheme {
            fill: "#EEF3FE",
            stroke: "#1F2329",
            text: "#1F2329",
            edge: "#1F2329",
            canvas: "#FFFFFF",
            font: "PingFang SC, Microsoft YaHei, sans-serif",
            radius: 8.0,
            stroke_width: 2.0,
        },
    }
}

fn port_point(n: &FlowNode, port: FlowPort) -> Point2D {
    let local = match port {
        FlowPort::Top => Point2D {
            x: n.x + n.w / 2.0,
            y: n.y,
        },
        FlowPort::Bottom => Point2D {
            x: n.x + n.w / 2.0,
            y: n.y + n.h,
        },
        FlowPort::Left => Point2D {
            x: n.x,
            y: n.y + n.h / 2.0,
        },
        FlowPort::Right => Point2D {
            x: n.x + n.w,
            y: n.y + n.h / 2.0,
        },
    };
    let Some(rot) = n.rot.filter(|&r| r != 0.0) else {
        return local;
    };
    let rad = rot.to_radians();
    let cx = n.x + n.w / 2.0;
    let cy = n.y + n.h / 2.0;
    let dx = local.x - cx;
    let dy = local.y - cy;
    Point2D {
        x: cx + dx * rad.cos() - dy * rad.sin(),
        y: cy + dx * rad.sin() + dy * rad.cos(),
    }
}

fn auto_ports(a: &FlowNode, b: &FlowNode) -> (FlowPort, FlowPort) {
    let dx = (b.x + b.w / 2.0) - (a.x + a.w / 2.0);
    let dy = (b.y + b.h / 2.0) - (a.y + a.h / 2.0);
    if dy.abs() >= dx.abs() {
        if dy >= 0.0 {
            (FlowPort::Bottom, FlowPort::Top)
        } else {
            (FlowPort::Top, FlowPort::Bottom)
        }
    } else if dx >= 0.0 {
        (FlowPort::Right, FlowPort::Left)
    } else {
        (FlowPort::Left, FlowPort::Right)
    }
}

fn port_dir(p: FlowPort) -> (f64, f64) {
    match p {
        FlowPort::Top => (0.0, -1.0),
        FlowPort::Bottom => (0.0, 1.0),
        FlowPort::Left => (-1.0, 0.0),
        FlowPort::Right => (1.0, 0.0),
    }
}

fn edge_path(e: &FlowEdge, a: &FlowNode, b: &FlowNode) -> (String, Point2D) {
    let (ap, bp) = auto_ports(a, b);
    let fp = e.from_port.unwrap_or(ap);
    let tp = e.to_port.unwrap_or(bp);
    let p1 = port_point(a, fp);
    let p2 = port_point(b, tp);
    let (d1x, d1y) = port_dir(fp);
    let (d2x, d2y) = port_dir(tp);
    let kind = e.kind.unwrap_or_default();

    if kind == FlowEdgeKind::Straight {
        return (
            format!("M{:.1},{:.1} L{:.1},{:.1}", p1.x, p1.y, p2.x, p2.y),
            Point2D {
                x: (p1.x + p2.x) / 2.0,
                y: (p1.y + p2.y) / 2.0,
            },
        );
    }
    if kind == FlowEdgeKind::Curve {
        let k = ((p2.x - p1.x).hypot(p2.y - p1.y) / 3.0).max(40.0);
        return (
            format!(
                "M{:.1},{:.1} C{:.1},{:.1} {:.1},{:.1} {:.1},{:.1}",
                p1.x,
                p1.y,
                p1.x + d1x * k,
                p1.y + d1y * k,
                p2.x + d2x * k,
                p2.y + d2y * k,
                p2.x,
                p2.y
            ),
            Point2D {
                x: (p1.x + p2.x) / 2.0,
                y: (p1.y + p2.y) / 2.0,
            },
        );
    }

    let g = 20.0;
    let s = Point2D {
        x: p1.x + d1x * g,
        y: p1.y + d1y * g,
    };
    let t = Point2D {
        x: p2.x + d2x * g,
        y: p2.y + d2y * g,
    };
    let vertical = d1y != 0.0;
    let pts = if vertical {
        let my = e.mid.unwrap_or((s.y + t.y) / 2.0);
        [
            p1,
            s,
            Point2D { x: s.x, y: my },
            Point2D { x: t.x, y: my },
            t,
            p2,
        ]
    } else {
        let mx = e.mid.unwrap_or((s.x + t.x) / 2.0);
        [
            p1,
            s,
            Point2D { x: mx, y: s.y },
            Point2D { x: mx, y: t.y },
            t,
            p2,
        ]
    };
    let d = format!(
        "M{}",
        pts.iter()
            .map(|pt| format!("{:.0},{:.0}", pt.x.round(), pt.y.round()))
            .collect::<Vec<_>>()
            .join(" L")
    );
    let mid = Point2D {
        x: (pts[2].x + pts[3].x) / 2.0,
        y: (pts[2].y + pts[3].y) / 2.0,
    };
    (d, mid)
}

struct PositionedTopic<'a> {
    topic: &'a MindTopic,
    x: f64,
    y: f64,
    w: f64,
    h: f64,
}

fn layout_mind_topics<'a>(
    topics: &'a [MindTopic],
    collapsed: &HashSet<&str>,
    styles: &BTreeMap<String, MindStyle>,
    descriptions: &BTreeMap<String, String>,
) -> Vec<PositionedTopic<'a>> {
    let mut children_map: HashMap<&str, Vec<&MindTopic>> = HashMap::new();
    for t in topics {
        if let Some(ref p) = t.parent {
            children_map.entry(p.as_str()).or_default().push(t);
        }
    }
    for g in children_map.values_mut() {
        g.sort_by(|a, b| a.order.cmp(&b.order).then_with(|| a.id.cmp(&b.id)));
    }

    let dims = |t: &MindTopic| -> (f64, f64) {
        let is_root = t.parent.is_none();
        let size = styles
            .get(&t.id)
            .and_then(|s| s.size)
            .unwrap_or(if is_root { 16 } else { 14 });
        let desc_lines = descriptions
            .get(&t.id)
            .filter(|d| !d.is_empty())
            .map(|d| d.split('\n').count())
            .unwrap_or(0);
        let title_w = (t.text.chars().count() as f64 * size as f64 + 32.0)
            .max(if is_root { 104.0 } else { 90.0 })
            .min(600.0);
        let title_h = (size + 16).max(if is_root { 48 } else { 30 }) as f64;
        let h = title_h
            + if desc_lines > 0 {
                desc_lines as f64 * 17.0 + 8.0
            } else {
                0.0
            };
        (title_w, h)
    };

    let mut sizes: HashMap<&str, f64> = HashMap::new();
    fn compute_subtree<'a>(
        t: &'a MindTopic,
        collapsed: &HashSet<&str>,
        children_map: &HashMap<&str, Vec<&'a MindTopic>>,
        dims: &dyn Fn(&MindTopic) -> (f64, f64),
        sizes: &mut HashMap<&'a str, f64>,
    ) -> f64 {
        let group: &[&MindTopic] = if collapsed.contains(t.id.as_str()) {
            &[]
        } else {
            children_map.get(t.id.as_str()).map(Vec::as_slice).unwrap_or(&[])
        };
        let sub_h = if group.is_empty() {
            40.0
        } else {
            group
                .iter()
                .map(|c| compute_subtree(c, collapsed, children_map, dims, sizes))
                .sum::<f64>()
                + (group.len() as f64 - 1.0) * 12.0
        };
        let h = (dims(t).1 + 10.0).max(sub_h);
        sizes.insert(t.id.as_str(), h);
        h
    }

    #[allow(clippy::too_many_arguments)]
    fn place<'a>(
        t: &'a MindTopic,
        x: f64,
        center_y: f64,
        collapsed: &HashSet<&str>,
        children_map: &HashMap<&str, Vec<&'a MindTopic>>,
        dims: &dyn Fn(&MindTopic) -> (f64, f64),
        sizes: &HashMap<&str, f64>,
        out: &mut Vec<PositionedTopic<'a>>,
    ) {
        let (w, h) = dims(t);
        out.push(PositionedTopic {
            topic: t,
            x,
            y: center_y - h / 2.0,
            w,
            h,
        });
        let group: &[&MindTopic] = if collapsed.contains(t.id.as_str()) {
            &[]
        } else {
            children_map.get(t.id.as_str()).map(Vec::as_slice).unwrap_or(&[])
        };
        let total_h: f64 = group.iter().map(|c| sizes[c.id.as_str()]).sum::<f64>()
            + (group.len().saturating_sub(1) as f64) * 12.0;
        let mut y = center_y - total_h / 2.0;
        for c in group {
            let ch = sizes[c.id.as_str()];
            place(c, x + w + 60.0, y + ch / 2.0, collapsed, children_map, dims, sizes, out);
            y += ch + 12.0;
        }
    }

    let mut out = Vec::new();
    for root in topics.iter().filter(|t| t.parent.is_none()) {
        compute_subtree(root, collapsed, &children_map, &dims, &mut sizes);
        let (_, rh) = dims(root);
        place(
            root,
            root.x.unwrap_or(0.0),
            root.y.unwrap_or(0.0) + rh / 2.0,
            collapsed,
            &children_map,
            &dims,
            &sizes,
            &mut out,
        );
    }
    out
}

fn render_node_shape_svg(n: &FlowNode, theme: &BoardTheme) -> String {
    let fill = n.fill.as_deref().unwrap_or(theme.fill);
    let stroke = n.stroke.as_deref().unwrap_or(theme.stroke);
    let sw = theme.stroke_width;
    let (x, y, w, h) = (n.x, n.y, n.w, n.h);
    let cx = x + w / 2.0;
    let cy = y + h / 2.0;

    match n.shape {
        FlowShape::Round => format!(
            r#"<rect x="{x}" y="{y}" width="{w}" height="{h}" rx="{:.1}" fill="{}" stroke="{}" stroke-width="{sw}"/>"#,
            14.0_f64.min(h / 2.0),
            escape_xml(fill),
            escape_xml(stroke)
        ),
        FlowShape::Terminator => format!(
            r#"<rect x="{x}" y="{y}" width="{w}" height="{h}" rx="{:.1}" fill="{}" stroke="{}" stroke-width="{sw}"/>"#,
            h / 2.0,
            escape_xml(fill),
            escape_xml(stroke)
        ),
        FlowShape::Ellipse | FlowShape::Actor => format!(
            r#"<ellipse cx="{cx}" cy="{cy}" rx="{:.1}" ry="{:.1}" fill="{}" stroke="{}" stroke-width="{sw}"/>"#,
            w / 2.0,
            h / 2.0,
            escape_xml(fill),
            escape_xml(stroke)
        ),
        FlowShape::Diamond => format!(
            r#"<polygon points="{cx},{y} {},{cy} {cx},{} {x},{cy}" fill="{}" stroke="{}" stroke-width="{sw}"/>"#,
            x + w,
            y + h,
            escape_xml(fill),
            escape_xml(stroke)
        ),
        FlowShape::Parallelogram => {
            let skew = 20.0_f64.min(w * 0.16);
            format!(
                r#"<polygon points="{},{y} {},{y} {},{} {x},{}" fill="{}" stroke="{}" stroke-width="{sw}"/>"#,
                x + skew,
                x + w,
                x + w - skew,
                y + h,
                y + h,
                escape_xml(fill),
                escape_xml(stroke)
            )
        }
        FlowShape::Hexagon => {
            let dx = 22.0_f64.min(w * 0.18);
            format!(
                r#"<polygon points="{},{y} {},{y} {},{cy} {},{} {},{} {x},{cy}" fill="{}" stroke="{}" stroke-width="{sw}"/>"#,
                x + dx,
                x + w - dx,
                x + w,
                x + w - dx,
                y + h,
                x + dx,
                y + h,
                escape_xml(fill),
                escape_xml(stroke)
            )
        }
        FlowShape::Triangle => format!(
            r#"<polygon points="{cx},{y} {},{} {x},{}" fill="{}" stroke="{}" stroke-width="{sw}"/>"#,
            x + w,
            y + h,
            y + h,
            escape_xml(fill),
            escape_xml(stroke)
        ),
        FlowShape::Cylinder => {
            let ry = 12.0_f64.min(h * 0.16);
            format!(
                r#"<path d="M {x} {} L {x} {} A {} {ry} 0 0 0 {} {} L {} {} Z" fill="{}" stroke="{}" stroke-width="{sw}"/><ellipse cx="{cx}" cy="{}" rx="{}" ry="{ry}" fill="{}" stroke="{}" stroke-width="{sw}"/>"#,
                y + ry,
                y + h - ry,
                w / 2.0,
                x + w,
                y + h - ry,
                x + w,
                y + ry,
                escape_xml(fill),
                escape_xml(stroke),
                y + ry,
                w / 2.0,
                escape_xml(fill),
                escape_xml(stroke)
            )
        }
        FlowShape::Text => String::new(),
        _ => format!(
            r#"<rect x="{x}" y="{y}" width="{w}" height="{h}" rx="{}" fill="{}" stroke="{}" stroke-width="{sw}"/>"#,
            theme.radius,
            escape_xml(fill),
            escape_xml(stroke)
        ),
    }
}

fn render_node_text_svg(n: &FlowNode, theme: &BoardTheme) -> String {
    if n.text.is_empty() {
        return String::new();
    }
    let lines: Vec<&str> = n.text.split('\n').collect();
    let font_size = n.size.unwrap_or(14.0);
    let line_h = font_size * 1.35;
    let start_y = n.y + n.h / 2.0 - ((lines.len() as f64 - 1.0) * line_h) / 2.0 + font_size * 0.35;
    let color = n.color.as_deref().unwrap_or(theme.text);
    let align = n.align.unwrap_or(FlowAlign::Center);
    let (anchor, tx) = match align {
        FlowAlign::Left => ("start", n.x + 10.0),
        FlowAlign::Right => ("end", n.x + n.w - 10.0),
        FlowAlign::Center => ("middle", n.x + n.w / 2.0),
    };
    let tspans: String = lines
        .iter()
        .enumerate()
        .map(|(i, line)| {
            let body = if line.is_empty() { " " } else { *line };
            format!(
                r#"<tspan x="{tx:.1}" y="{:.1}">{}</tspan>"#,
                start_y + i as f64 * line_h,
                escape_xml(body)
            )
        })
        .collect();
    format!(
        r#"<text font-family="{}" font-size="{font_size}" fill="{}" text-anchor="{anchor}">{tspans}</text>"#,
        escape_xml(theme.font),
        escape_xml(color)
    )
}

/// Render a [`FlowGraph`] (flowchart nodes/edges, mindmap, and ink strokes) into an SVG string.
pub fn render_board_svg(graph: &FlowGraph, options: &BoardSvgOptions) -> String {
    let padding = options.padding;
    let theme = board_theme_of(&graph.theme);
    let bg = options.background.as_deref().unwrap_or(theme.canvas);
    let collapsed_set: HashSet<&str> = graph.mind_collapsed.iter().map(String::as_str).collect();
    let positioned_mind = if graph.mind.is_empty() {
        Vec::new()
    } else {
        layout_mind_topics(
            &graph.mind,
            &collapsed_set,
            &graph.mind_styles,
            &graph.mind_descriptions,
        )
    };

    let mut min_x = f64::INFINITY;
    let mut min_y = f64::INFINITY;
    let mut max_x = f64::NEG_INFINITY;
    let mut max_y = f64::NEG_INFINITY;
    let mut include = |x: f64, y: f64| {
        min_x = min_x.min(x);
        min_y = min_y.min(y);
        max_x = max_x.max(x);
        max_y = max_y.max(y);
    };

    for n in &graph.nodes {
        include(n.x, n.y);
        include(n.x + n.w, n.y + n.h);
    }
    for item in &positioned_mind {
        include(item.x, item.y);
        include(item.x + item.w, item.y + item.h);
    }
    for s in &graph.strokes {
        for p in &s.points {
            include(p.x, p.y);
        }
    }

    if !min_x.is_finite() {
        min_x = 0.0;
        min_y = 0.0;
        max_x = 400.0;
        max_y = 240.0;
    }

    let vx = (min_x - padding).floor() as i64;
    let vy = (min_y - padding).floor() as i64;
    let vw = ((max_x - min_x + padding * 2.0).ceil() as i64).max(120);
    let vh = ((max_y - min_y + padding * 2.0).ceil() as i64).max(80);

    let nodes_by_id: HashMap<&str, &FlowNode> =
        graph.nodes.iter().map(|n| (n.id.as_str(), n)).collect();
    let mut parts = format!(
        r#"<rect x="{vx}" y="{vy}" width="{vw}" height="{vh}" fill="{}"/>"#,
        escape_xml(bg)
    );

    for edge in &graph.edges {
        let (Some(&from), Some(&to)) = (
            nodes_by_id.get(edge.from.as_str()),
            nodes_by_id.get(edge.to.as_str()),
        ) else {
            continue;
        };
        let (d, mid) = edge_path(edge, from, to);
        let stroke = edge.color.as_deref().unwrap_or(theme.edge);
        let dash = if edge.dashed {
            r#" stroke-dasharray="6 4""#
        } else {
            ""
        };
        let arrow = edge.arrow.unwrap_or(FlowArrow::End);
        let marker_end = if arrow == FlowArrow::None {
            ""
        } else {
            r#" marker-end="url(#wb-arrow)""#
        };
        let marker_start = if arrow == FlowArrow::Both {
            r#" marker-start="url(#wb-arrow-start)""#
        } else {
            ""
        };
        let label_xml = match &edge.label {
            Some(lbl) if !lbl.is_empty() => {
                let bw = (lbl.chars().count() as f64 * 8.0 + 14.0).max(36.0);
                let bh = 22.0;
                format!(
                    r#"<rect x="{:.1}" y="{:.1}" width="{bw}" height="{bh}" rx="4" fill="{}"/><text x="{:.1}" y="{:.1}" font-family="{}" font-size="12" fill="{}" text-anchor="middle">{}</text>"#,
                    mid.x - bw / 2.0,
                    mid.y - bh / 2.0,
                    escape_xml(theme.canvas),
                    mid.x,
                    mid.y + 4.0,
                    escape_xml(theme.font),
                    escape_xml(theme.text),
                    escape_xml(lbl)
                )
            }
            _ => String::new(),
        };
        let _ = write!(
            parts,
            r#"<g data-edge-id="{}"><path d="{d}" fill="none" stroke="{}" stroke-width="1.8"{dash}{marker_start}{marker_end}/>{label_xml}</g>"#,
            escape_xml(&edge.id),
            escape_xml(stroke)
        );
    }

    for node in &graph.nodes {
        let rot = match node.rot {
            Some(r) if r != 0.0 => format!(
                r#" transform="rotate({r} {} {})""#,
                node.x + node.w / 2.0,
                node.y + node.h / 2.0
            ),
            _ => String::new(),
        };
        let _ = write!(
            parts,
            r#"<g data-node-id="{}"{rot}>{}{}</g>"#,
            escape_xml(&node.id),
            render_node_shape_svg(node, &theme),
            render_node_text_svg(node, &theme)
        );
    }

    if !positioned_mind.is_empty() {
        let pos_by_id: HashMap<&str, &PositionedTopic<'_>> = positioned_mind
            .iter()
            .map(|p| (p.topic.id.as_str(), p))
            .collect();
        for item in &positioned_mind {
            if let Some(ref pid) = item.topic.parent {
                if let Some(&parent_pos) = pos_by_id.get(pid.as_str()) {
                    let x1 = parent_pos.x + parent_pos.w;
                    let y1 = parent_pos.y + parent_pos.h / 2.0;
                    let x2 = item.x;
                    let y2 = item.y + item.h / 2.0;
                    let mx = (x1 + x2) / 2.0;
                    let _ = write!(
                        parts,
                        r#"<path d="M {x1} {y1} C {mx} {y1} {mx} {y2} {x2} {y2}" fill="none" stroke="{}" stroke-width="1.6"/>"#,
                        escape_xml(theme.edge)
                    );
                }
            }
        }
        for item in &positioned_mind {
            let style = graph.mind_styles.get(&item.topic.id);
            let paint = graph.mind_paints.get(&item.topic.id);
            let is_root = item.topic.parent.is_none();
            let fill = paint
                .and_then(|p| p.fill.as_deref())
                .filter(|f| *f != "none")
                .unwrap_or(if is_root { "#5b7ff1" } else { "#eef3fe" });
            let stroke = paint
                .and_then(|p| p.stroke.as_deref())
                .unwrap_or("#3370ff");
            let txt_color = style
                .and_then(|s| s.color.as_deref())
                .unwrap_or(if is_root { "#ffffff" } else { "#1f2329" });
            let rx = if style.and_then(|s| s.shape.as_deref()) == Some("oval") {
                item.h / 2.0
            } else {
                8.0
            };
            let _ = write!(
                parts,
                r#"<g data-mind-id="{}"><rect x="{}" y="{}" width="{}" height="{}" rx="{rx}" fill="{}" stroke="{}" stroke-width="{}"/><text x="{:.1}" y="{:.1}" font-family="{}" font-size="{}" fill="{}" text-anchor="middle">{}</text></g>"#,
                escape_xml(&item.topic.id),
                item.x,
                item.y,
                item.w,
                item.h,
                escape_xml(fill),
                escape_xml(stroke),
                paint.and_then(|p| p.width).unwrap_or(1),
                item.x + item.w / 2.0,
                item.y + item.h / 2.0 + 5.0,
                escape_xml(theme.font),
                style.and_then(|s| s.size).unwrap_or(14),
                escape_xml(txt_color),
                escape_xml(&item.topic.text)
            );
        }
    }

    for stroke in &graph.strokes {
        if stroke.points.is_empty() {
            continue;
        }
        let d: String = stroke
            .points
            .iter()
            .enumerate()
            .map(|(idx, p)| format!("{} {} {}", if idx == 0 { "M" } else { "L" }, p.x, p.y))
            .collect::<Vec<_>>()
            .join(" ");
        let opacity = if stroke.marker {
            r#" opacity="0.4""#
        } else {
            ""
        };
        let _ = write!(
            parts,
            r#"<path data-stroke-id="{}" d="{d}" fill="none" stroke="{}" stroke-width="{}" stroke-linecap="round" stroke-linejoin="round"{opacity}/>"#,
            escape_xml(&stroke.id),
            escape_xml(&stroke.color),
            stroke.width
        );
    }

    let defs = concat!(
        r#"<defs>"#,
        r#"<marker id="wb-arrow" viewBox="0 0 10 10" refX="8" refY="5" markerWidth="6" markerHeight="6" orient="auto"><path d="M 0 0 L 10 5 L 0 10 z" fill="context-stroke"/></marker>"#,
        r#"<marker id="wb-arrow-start" viewBox="0 0 10 10" refX="2" refY="5" markerWidth="6" markerHeight="6" orient="auto"><path d="M 10 0 L 0 5 L 10 10 z" fill="context-stroke"/></marker>"#,
        r#"</defs>"#,
    );

    format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="{vx} {vy} {vw} {vh}" width="{vw}" height="{vh}">{defs}{parts}</svg>"#
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mermaid_flowchart_td_lr_and_mindmap_roundtrip() {
        let td = "flowchart LR\n  A([Start]) -->|go| B{Check}\n  B -.->|retry| C[(DB)]\n";
        let graph = from_mermaid(td, &FromMermaidOptions::default());
        assert_eq!(graph.direction, Some(FlowDirection::Lr));
        assert_eq!(graph.nodes.len(), 3);
        assert_eq!(graph.edges.len(), 2);
        assert_eq!(graph.nodes[0].shape, FlowShape::Terminator);
        assert_eq!(graph.nodes[1].shape, FlowShape::Diamond);
        assert_eq!(graph.nodes[2].shape, FlowShape::Cylinder);
        assert!(graph.edges[1].dashed);

        let svg = render_board_svg(&graph, &BoardSvgOptions::default());
        assert!(svg.contains("<svg "));
        assert!(svg.contains("Start"));
        assert!(svg.contains("<polygon"));

        let exported = to_mermaid(&graph);
        assert!(exported.starts_with("flowchart LR"));
        let reparsed = from_mermaid(&exported, &FromMermaidOptions::default());
        assert_eq!(reparsed.nodes.len(), 3);
        assert_eq!(reparsed.edges.len(), 2);

        // Mindmap Mermaid
        let mm = "mindmap\n  root((Product))\n    Frontend\n      React\n    Backend\n";
        let mm_graph = from_mermaid(mm, &FromMermaidOptions::default());
        assert_eq!(mm_graph.mind.len(), 4);
        let mm_svg = render_board_svg(&mm_graph, &BoardSvgOptions::default());
        assert!(mm_svg.contains("Product"));
        assert!(mm_svg.contains("Frontend"));
        let mm_exported = to_mermaid(&mm_graph);
        assert!(mm_exported.starts_with("mindmap"));
        let mm_reparsed = from_mermaid(&mm_exported, &FromMermaidOptions::default());
        assert_eq!(mm_reparsed.mind.len(), 4);
    }

    #[test]
    fn xmind_json_and_legacy_xml_roundtrip() {
        let mut graph = from_mermaid(
            "mindmap\n  root((Roadmap))\n    Q1\n    Q2\n",
            &FromMermaidOptions::default(),
        );
        graph.mind_collapsed.push("m2".to_string());
        graph
            .mind_descriptions
            .insert("m1".to_string(), "Annual plan".to_string());
        graph.mind_styles.insert(
            "m1".to_string(),
            MindStyle {
                shape: Some("oval".to_string()),
                size: Some(18),
                color: Some("#ffffff".to_string()),
            },
        );

        let xmind_bytes = export_mindmap_to_xmind(&graph).unwrap();
        let imported = parse_xmind_to_mindmap(&xmind_bytes, &XmindImportOptions::default()).unwrap();
        assert_eq!(imported.topic_count, 3);
        assert_eq!(imported.sheet_count, 1);
        assert!(imported.mind.iter().any(|t| t.text == "Roadmap"));
        assert!(imported
            .mind_descriptions
            .values()
            .any(|v| v == "Annual plan"));

        // Legacy XMind 8 content.xml
        let legacy_xml = r#"<?xml version="1.0" encoding="UTF-8"?>
<xmap-content>
  <sheet id="s1">
    <topic id="t1"><title>Legacy Root</title>
      <notes><plain>Root note</plain></notes>
      <children><topics type="attached">
        <topic id="t2" branch="folded"><title>Child 1</title>
          <children><topics type="attached">
            <topic id="t3"><title>Leaf</title></topic>
          </topics></children>
        </topic>
      </topics></children>
    </topic>
  </sheet>
</xmap-content>"#;
        let legacy_zip = create_zip_with_options(
            &[ZipEntryInput::new("content.xml", legacy_xml.as_bytes().to_vec())],
            ZipCreateOptions::default(),
        )
        .unwrap();
        let legacy = parse_xmind_to_mindmap(&legacy_zip, &XmindImportOptions::default()).unwrap();
        assert_eq!(legacy.topic_count, 3);
        assert_eq!(legacy.mind_collapsed.len(), 1);
    }
}
