//! `.op` values whose JSON shape is richer than the typed model.
//!
//! OP Studio writes a token reference where a number usually goes
//! (`"gap": "$--space-section"`) and styled segments where text usually goes
//! (`"content": [{ "text": … }]`). [`lift_values`] replaces them with the plain
//! value the model understands and parks the original beside it;
//! [`restore_values`] puts the original back on save unless the plain value was
//! edited in the meantime.

use serde::de::{self, Deserializer};
use serde::ser::{SerializeSeq, Serializer};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Number, Value};

use super::{OpNode, OpPage};

/// Node key holding `{ field: { "raw": original, "value": plain } }`.
pub(super) const LIFTED_KEY: &str = "$lifted";

const NUMERIC_FIELDS: [&str; 12] = [
    "x",
    "y",
    "gap",
    "padding",
    "opacity",
    "rotation",
    "fontSize",
    "lineHeight",
    "cornerRadius",
    "width",
    "height",
    "fontWeight",
];

/// Stroke thickness: one width, or one per side.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum OpThickness {
    Uniform(f32),
    /// Written as `[top, right, bottom, left]`.
    List([f32; 4]),
    /// Written as `{ "top": …, "bottom": … }`, listing only the sides present.
    Named([Option<f32>; 4]),
}

const SIDE_NAMES: [&str; 4] = ["top", "right", "bottom", "left"];

impl OpThickness {
    /// `[top, right, bottom, left]`.
    pub fn sides(&self) -> [f32; 4] {
        match *self {
            Self::Uniform(width) => [width; 4],
            Self::List(sides) => sides,
            Self::Named(sides) => sides.map(|side| side.unwrap_or(0.0)),
        }
    }

    pub fn max(&self) -> f32 {
        self.sides().into_iter().fold(0.0, f32::max)
    }
}

impl Default for OpThickness {
    fn default() -> Self {
        Self::Uniform(1.0)
    }
}

impl From<f32> for OpThickness {
    fn from(width: f32) -> Self {
        Self::Uniform(width)
    }
}

impl Serialize for OpThickness {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        match self {
            Self::Uniform(width) => serializer.serialize_f32(*width),
            Self::List(sides) => {
                let mut seq = serializer.serialize_seq(Some(4))?;
                for side in sides {
                    seq.serialize_element(side)?;
                }
                seq.end()
            }
            Self::Named(sides) => serializer.collect_map(
                SIDE_NAMES
                    .iter()
                    .zip(sides)
                    .filter_map(|(name, side)| side.map(|side| (name, side))),
            ),
        }
    }
}

impl<'de> Deserialize<'de> for OpThickness {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let number = |value: &Value| value.as_f64().map(|v| v as f32);
        match Value::deserialize(deserializer)? {
            Value::Null => Ok(Self::default()),
            Value::Object(map) => Ok(Self::Named(
                SIDE_NAMES.map(|name| map.get(name).and_then(number)),
            )),
            Value::Array(items) => {
                let sides: Vec<f32> = items.iter().filter_map(number).collect();
                match sides.as_slice() {
                    [] => Ok(Self::Uniform(0.0)),
                    [all] => Ok(Self::Uniform(*all)),
                    [y, x] => Ok(Self::List([*y, *x, *y, *x])),
                    [top, x, bottom] => Ok(Self::List([*top, *x, *bottom, *x])),
                    [top, right, bottom, left, ..] => {
                        Ok(Self::List([*top, *right, *bottom, *left]))
                    }
                }
            }
            other => number(&other).map(Self::Uniform).ok_or_else(|| {
                de::Error::custom("expected a number, list, or sides for thickness")
            }),
        }
    }
}

/// Replaces token references and styled text throughout a document.
pub(super) fn lift_values(document: &mut Value) {
    let variables = document.get("variables").cloned().unwrap_or(Value::Null);
    for_each_root(document, &mut |node| lift_node(node, &variables));
}

/// Reverses [`lift_values`] on a serialized document.
pub(super) fn restore_values(document: &mut Value) {
    for_each_root(document, &mut restore_node);
}

pub(super) fn has_lifted_values(pages: &[OpPage]) -> bool {
    fn any(nodes: &[OpNode]) -> bool {
        nodes
            .iter()
            .any(|node| node.extra.contains_key(LIFTED_KEY) || any(&node.children))
    }
    pages.iter().any(|page| any(&page.children))
}

fn for_each_root(document: &mut Value, visit: &mut dyn FnMut(&mut Map<String, Value>)) {
    let mut visit_list = |list: Option<&mut Value>| {
        for node in list.and_then(Value::as_array_mut).into_iter().flatten() {
            if let Some(node) = node.as_object_mut() {
                visit(node);
            }
        }
    };
    visit_list(document.get_mut("children"));
    if let Some(pages) = document.get_mut("pages").and_then(Value::as_array_mut) {
        for page in pages {
            visit_list(page.get_mut("children"));
        }
    }
}

fn lift_node(node: &mut Map<String, Value>, variables: &Value) {
    let mut lifted = Map::new();
    for field in NUMERIC_FIELDS {
        let Some(Value::String(raw)) = node.get(field) else {
            continue;
        };
        if !raw.trim_start().starts_with('$') && !raw.trim_start().starts_with("var(") {
            continue;
        }
        let plain = token_number(raw, variables, 0).unwrap_or_else(|| {
            // An unknown token must not hide or collapse the node.
            Number::from(if field == "opacity" { 1 } else { 0 })
        });
        let raw = raw.clone();
        park(node, &mut lifted, field, Value::String(raw), plain.into());
    }
    if let Some(Value::Array(segments)) = node.get("content") {
        let text: String = segments
            .iter()
            .filter_map(|segment| segment.get("text").and_then(Value::as_str))
            .collect();
        let raw = Value::Array(segments.clone());
        park(node, &mut lifted, "content", raw, Value::String(text));
    }
    if !lifted.is_empty() {
        node.insert(LIFTED_KEY.to_string(), Value::Object(lifted));
    }
    for child in node
        .get_mut("children")
        .and_then(Value::as_array_mut)
        .into_iter()
        .flatten()
    {
        if let Some(child) = child.as_object_mut() {
            lift_node(child, variables);
        }
    }
}

fn park(
    node: &mut Map<String, Value>,
    lifted: &mut Map<String, Value>,
    field: &str,
    raw: Value,
    plain: Value,
) {
    let mut entry = Map::new();
    entry.insert("raw".to_string(), raw);
    entry.insert("value".to_string(), plain.clone());
    lifted.insert(field.to_string(), Value::Object(entry));
    node.insert(field.to_string(), plain);
}

fn restore_node(node: &mut Map<String, Value>) {
    if let Some(Value::Object(lifted)) = node.remove(LIFTED_KEY) {
        for (field, entry) in lifted {
            // A default (such as opacity 1) is left out when serializing, so an
            // absent field also counts as unedited.
            let unedited = match (node.get(&field), entry.get("value")) {
                (None, _) => true,
                (Some(now), Some(then)) => same_value(now, then),
                _ => false,
            };
            if let (true, Some(raw)) = (unedited, entry.get("raw")) {
                node.insert(field, raw.clone());
            }
        }
    }
    for child in node
        .get_mut("children")
        .and_then(Value::as_array_mut)
        .into_iter()
        .flatten()
    {
        if let Some(child) = child.as_object_mut() {
            restore_node(child);
        }
    }
}

fn same_value(a: &Value, b: &Value) -> bool {
    match (a.as_f64(), b.as_f64()) {
        (Some(a), Some(b)) => (a - b).abs() < 1e-3,
        _ => a == b,
    }
}

fn token_number(raw: &str, variables: &Value, depth: usize) -> Option<Number> {
    let name = super::extract_var_name(raw.trim())?;
    let variable = variables.get(name)?;
    number_in(
        variable.get("value").unwrap_or(variable),
        variables,
        depth + 1,
    )
}

fn number_in(value: &Value, variables: &Value, depth: usize) -> Option<Number> {
    if depth > 8 {
        return None;
    }
    match value {
        Value::Number(number) => Some(number.clone()),
        Value::String(text) => token_number(text, variables, depth).or_else(|| {
            let text = text.trim().trim_end_matches("px");
            text.parse::<f64>().ok().and_then(Number::from_f64)
        }),
        // Themed values: the first theme is the one on screen.
        Value::Array(items) => {
            let first = items.first()?;
            number_in(first.get("value").unwrap_or(first), variables, depth + 1)
        }
        Value::Object(map) => number_in(
            map.get("default").or_else(|| map.get("value"))?,
            variables,
            depth + 1,
        ),
        _ => None,
    }
}

#[cfg(test)]
#[path = "wire_tests.rs"]
mod tests;
