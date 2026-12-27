//! JSON Canvas 1.0 ↔ editable project board. Keep only structural metadata
//! outside the board. Removed nodes, text and previous values must never be
//! resurrected on export, even if an old metadata sidecar is supplied.
use crate::{BoardEdge, BoardNode, WhiteboardDoc};
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet, VecDeque};

const COLORS: [&str; 6] = [
    "#ef4444", "#f97316", "#eab308", "#22c55e", "#06b6d4", "#8b5cf6",
];
const DEFAULT: &str = "#dbeafe";

fn color(s: &str) -> &str {
    if s.starts_with('#') && s.len() == 7 && s[1..].bytes().all(|x| x.is_ascii_hexdigit()) {
        s
    } else if let Some(index) = s.parse::<usize>().ok().and_then(|n| n.checked_sub(1)) {
        COLORS.get(index).copied().unwrap_or(DEFAULT)
    } else {
        DEFAULT
    }
}
fn parse(text: &str) -> Result<Value, String> {
    if text.len() > 20 * 1024 * 1024 {
        return Err("Canvas exceeds 20 MiB".into());
    }
    let root: Value = serde_json::from_str(text).map_err(|_| "Invalid JSON Canvas")?;
    if !root.is_object()
        || root.get("nodes").is_some_and(|v| !v.is_array())
        || root.get("edges").is_some_and(|v| !v.is_array())
    {
        return Err("Expected a JSON Canvas object".into());
    }
    Ok(root)
}
fn source<'a>(root: &'a Value, field: &str) -> &'a [Value] {
    root[field]
        .as_array()
        .map(Vec::as_slice)
        .unwrap_or_default()
}
fn field<'a>(obj: &'a Value, name: &str) -> Result<&'a str, String> {
    obj[name]
        .as_str()
        .ok_or_else(|| format!("Invalid Canvas field {name}"))
}
fn keep(obj: &Value, keys: &[&str]) -> Value {
    let mut clean = json!({});
    for k in keys {
        if let Some(v) = obj[*k].as_str().filter(|s| s.len() <= 256) {
            clean[*k] = Value::String(v.into())
        }
    }
    clean
}
pub fn metadata(original: &str) -> Result<String, String> {
    let value = parse(original)?;
    let nodes = source(&value, "nodes")
        .iter()
        .map(|node| keep(node, &["id", "type", "color", "backgroundStyle"]))
        .collect::<Vec<_>>();
    let edges = source(&value, "edges")
        .iter()
        .map(|edge| {
            keep(
                edge,
                &[
                    "id", "fromNode", "toNode", "fromEnd", "toEnd", "fromSide", "toSide", "color",
                ],
            )
        })
        .collect::<Vec<_>>();
    Ok(json!({"nodes":nodes,"edges":edges}).to_string())
}
fn relative_file(path: &str) -> bool {
    !path.is_empty()
        && !path.contains(['\\', ':', '\r', '\n', '\0'])
        && path
            .split('/')
            .all(|c| !c.is_empty() && !c.starts_with('.'))
}
fn number(obj: &Value, k: &str) -> Result<f32, String> {
    obj[k]
        .as_f64()
        .filter(|v| v.abs() <= 10_000_000.)
        .map(|v| v as f32)
        .ok_or_else(|| format!("Invalid Canvas coordinate {k}"))
}

pub fn import_canvas(
    text: &str,
    doc_id: u64,
    title: &str,
) -> Result<(WhiteboardDoc, Vec<String>), String> {
    let value = parse(text)?;
    if source(&value, "nodes").len() > 5_000 || source(&value, "edges").len() > 20_000 {
        return Err("Too many Canvas nodes or edges".into());
    }
    let mut warnings = BTreeSet::new();
    let mut ids = BTreeSet::new();
    let mut nodes = vec![];
    for node in source(&value, "nodes") {
        let id = field(node, "id")?;
        if id.is_empty() || id.len() > 256 || !ids.insert(id) {
            return Err("Duplicate or invalid Canvas node ID".into());
        }
        let (kind, label) = match field(node, "type")? {
            "text" => ("sticky", field(node, "text")?.into()),
            "file" => {
                let path = field(node, "file")?;
                let sub = node["subpath"].as_str().unwrap_or("");
                if !relative_file(path)
                    || (!sub.is_empty() && !sub.starts_with('#'))
                    || sub.contains(['\r', '\n', '\0'])
                {
                    return Err("Canvas file target is outside the project".into());
                }
                ("canvas-file", format!("[[{path}{sub}]]"))
            }
            "link" => ("canvas-link", field(node, "url")?.into()),
            "group" => {
                if node.get("background").is_some() {
                    warnings.insert("Group backgrounds are not included".to_owned());
                }
                ("canvas-group", node["label"].as_str().unwrap_or("").into())
            }
            typ => return Err(format!("Unsupported Canvas node type: {typ}")),
        };
        if node.as_object().is_some_and(|o| {
            o.keys().any(|k| {
                !matches!(
                    k.as_str(),
                    "id" | "type"
                        | "x"
                        | "y"
                        | "width"
                        | "height"
                        | "text"
                        | "label"
                        | "color"
                        | "file"
                        | "subpath"
                        | "url"
                        | "backgroundStyle"
                )
            })
        }) {
            warnings.insert("Custom Canvas node metadata is not included".into());
        }
        let (w, h) = (number(node, "width")?, number(node, "height")?);
        if w < 1. || h < 1. {
            return Err("Invalid Canvas dimensions".into());
        }
        nodes.push(BoardNode {
            id: id.into(),
            kind: kind.into(),
            label,
            x: number(node, "x")?,
            y: number(node, "y")?,
            w,
            h,
            color_hex: color(node["color"].as_str().unwrap_or("")).into(),
        });
    }
    let mut edges = vec![];
    let mut edge_ids = BTreeSet::new();
    for edge in source(&value, "edges") {
        let (from, to) = (field(edge, "fromNode")?, field(edge, "toNode")?);
        if !ids.contains(from) || !ids.contains(to) {
            return Err("Canvas edge refers to a missing node".into());
        }
        let id = field(edge, "id")?;
        if id.is_empty() || id.len() > 256 || !edge_ids.insert(id) {
            return Err("Duplicate or invalid Canvas edge ID".into());
        }
        edges.push(BoardEdge {
            from: from.into(),
            to: to.into(),
            label: edge["label"].as_str().unwrap_or("").into(),
        });
    }
    Ok((
        WhiteboardDoc {
            doc_id,
            title: title.into(),
            revision: 1,
            nodes,
            edges,
        },
        warnings.into_iter().collect(),
    ))
}

pub fn export_canvas(
    board: &WhiteboardDoc,
    original: Option<&str>,
) -> Result<(String, Vec<String>), String> {
    let shape = original
        .map(metadata)
        .transpose()?
        .map(|s| parse(&s))
        .transpose()?
        .unwrap_or_default();
    let mut warnings = BTreeSet::new();
    let previous: BTreeMap<_, _> = source(&shape, "nodes")
        .iter()
        .filter_map(|n| Some((n["id"].as_str()?, n)))
        .collect();
    let mut nodes = vec![];
    let mut ids = BTreeSet::new();
    for n in &board.nodes {
        if n.id.is_empty()
            || !ids.insert(n.id.as_str())
            || [n.x, n.y, n.w, n.h].iter().any(|c| !c.is_finite())
        {
            return Err("Invalid board geometry or duplicate ID".into());
        }
        let mut row = json!({"id":n.id,"x":n.x.round() as i64,"y":n.y.round() as i64,"width":n.w.max(1.).round() as i64,"height":n.h.max(1.).round() as i64});
        let saved_color = previous
            .get(n.id.as_str())
            .and_then(|v| v["color"].as_str());
        if let Some(c) = saved_color.filter(|s| color(s) == n.color_hex) {
            row["color"] = json!(c);
        } else if n.color_hex != DEFAULT {
            row["color"] = json!(color(&n.color_hex));
        }
        match n.kind.as_str() {
            "canvas-group" | "group" => {
                row["type"] = json!("group");
                row["label"] = json!(n.label);
            }
            "canvas-link" if n.label.starts_with("https://") || n.label.starts_with("http://") => {
                row["type"] = json!("link");
                row["url"] = json!(n.label);
            }
            "canvas-file" | "project-paragraph" | "project-design" | "project-chart" => {
                let target = n
                    .label
                    .strip_prefix("[[")
                    .and_then(|s| s.strip_suffix("]]"))
                    .unwrap_or("");
                let (path, sub) = target.split_once('#').unwrap_or((target, ""));
                // Root-disambiguated wikilinks are always relative in Canvas.
                let path = path.strip_prefix('/').unwrap_or(path);
                if relative_file(path) {
                    row["type"] = json!("file");
                    row["file"] = json!(path);
                    if !sub.is_empty() {
                        row["subpath"] = json!(format!("#{sub}"))
                    }
                } else {
                    warnings.insert("Unsupported file bindings were exported as text");
                    row["type"] = json!("text");
                    row["text"] = json!(n.label);
                }
                if n.kind != "canvas-file" {
                    warnings.insert("OpenLark bindings are static references in JSON Canvas");
                }
            }
            kind => {
                if !matches!(kind, "text" | "sticky") {
                    warnings.insert("Custom board blocks were exported as text");
                }
                row["type"] = json!("text");
                row["text"] = json!(n.label);
            }
        }
        nodes.push(row);
    }
    let mut prior = BTreeMap::<(&str, &str), VecDeque<&Value>>::new();
    for edge in source(&shape, "edges") {
        if let (Some(f), Some(t)) = (edge["fromNode"].as_str(), edge["toNode"].as_str()) {
            prior.entry((f, t)).or_default().push_back(edge);
        }
    }
    let mut edges = vec![];
    let mut edge_ids = BTreeSet::new();
    for (idx, e) in board.edges.iter().enumerate() {
        if !ids.contains(e.from.as_str()) || !ids.contains(e.to.as_str()) {
            return Err("Board edge refers to a missing node".into());
        }
        let mut row = prior
            .get_mut(&(e.from.as_str(), e.to.as_str()))
            .and_then(|q| q.pop_front())
            .cloned()
            .unwrap_or_else(|| json!({}));
        let mut id = row["id"].as_str().unwrap_or("").to_owned();
        if id.is_empty() || !edge_ids.insert(id.clone()) {
            id = format!("edge-{idx}");
            while !edge_ids.insert(id.clone()) {
                id.push('_')
            }
        }
        row["id"] = json!(id);
        row["fromNode"] = json!(e.from);
        row["toNode"] = json!(e.to);
        if !e.label.is_empty() {
            row["label"] = json!(e.label);
        }
        edges.push(row);
    }
    Ok((
        json!({"nodes":nodes,"edges":edges}).to_string(),
        warnings.into_iter().map(String::from).collect(),
    ))
}
