//! A lossless editor for simple frontmatter fields. Never deserialize and
//! re-serialize an entire YAML document just to change one property.
use std::collections::{BTreeMap, BTreeSet};
use std::ops::Range;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum FieldType {
    Text,
    Date,
    Number,
    Person,
    Status,
    Tags,
    List,
    Boolean,
    Raw,
}

#[derive(Clone, Debug)]
pub struct Field {
    pub kind: FieldType,
    pub values: Vec<String>,
    pub raw: String,
    pub(super) range: Range<usize>,
    comment: String,
}

#[derive(Clone, Debug, Default)]
pub struct Properties {
    pub fields: BTreeMap<String, Field>,
    pub body: usize,
    pub issues: BTreeSet<String>,
    malformed: bool,
}

pub(crate) fn scalar(raw: &str) -> Option<String> {
    let raw = raw.trim();
    if raw.starts_with('"') {
        return serde_json::from_str::<String>(raw).ok();
    }
    if raw.starts_with('\'') {
        return raw
            .get(1..)?
            .strip_suffix('\'')
            .map(|s| s.replace("''", "'"));
    }
    if raw.is_empty()
        || raw.starts_with(['{', '[', '!', '&', '*', '|', '>', '%', '@', '`'])
        || raw.contains(": ")
        || raw.contains(['\r', '\n'])
    {
        return None;
    }
    Some(raw.to_owned())
}

// The comment delimiter only applies outside quoted strings.
pub(crate) fn uncomment(s: &str) -> (&str, &str) {
    let mut quote = None;
    let mut escaped = false;
    let mut space = true;
    for (offset, c) in s.char_indices() {
        if escaped {
            escaped = false;
            continue;
        }
        if Some('"') == quote && c == '\\' {
            escaped = true;
            continue;
        }
        if quote.is_some() {
            if quote == Some(c) {
                quote = None;
            }
        } else if c == '#' && space {
            let prefix = s[..offset].trim_end();
            return (prefix, &s[prefix.len()..]);
        } else if matches!(c, '\'' | '"') {
            quote = Some(c)
        }
        space = c.is_whitespace();
    }
    (s.trim_end(), "")
}

fn list(s: &str) -> Option<Vec<String>> {
    let trimmed = s.trim();
    if trimmed.starts_with('[') {
        let inside = trimmed.strip_prefix('[')?.strip_suffix(']')?;
        if inside.trim().is_empty() {
            return Some(vec![]);
        }
        let (mut open, mut start, mut escaped) = (None, 0, false);
        let mut items = vec![];
        for (i, c) in inside.char_indices() {
            if escaped {
                escaped = false;
                continue;
            }
            if open == Some('"') && c == '\\' {
                escaped = true;
                continue;
            }
            if open.is_some() {
                if open == Some(c) {
                    open = None;
                }
            } else if c == ',' {
                items.push(scalar(&inside[start..i])?);
                start = i + 1;
            } else if matches!(c, '\'' | '"') {
                open = Some(c)
            }
        }
        if open.is_some() {
            return None;
        }
        items.push(scalar(&inside[start..])?);
        return Some(items);
    }
    if trimmed.starts_with("- ") && (s.contains('\n') || s.starts_with(' ')) {
        return trimmed
            .lines()
            .map(|line| scalar(uncomment(line.trim().strip_prefix("- ")?).0))
            .collect();
    }
    None
}

pub fn valid_date(s: &str) -> bool {
    if s.len() != 10
        || !s.bytes().enumerate().all(|(n, b)| {
            if matches!(n, 4 | 7) {
                b == b'-'
            } else {
                b.is_ascii_digit()
            }
        })
    {
        return false;
    }
    let year = s[..4].parse::<u32>().unwrap_or_default();
    let month = s[5..7].parse::<usize>().unwrap_or_default();
    let day = s[8..].parse::<u32>().unwrap_or_default();
    let leap = year % 4 == 0 && (year % 100 != 0 || year % 400 == 0);
    year > 0
        && day > 0
        && day
            <= [
                0,
                31,
                if leap { 29 } else { 28 },
                31,
                30,
                31,
                30,
                31,
                31,
                30,
                31,
                30,
                31,
            ]
            .get(month)
            .copied()
            .unwrap_or_default()
}

fn classify(key: &str, raw: &str) -> (FieldType, Vec<String>) {
    let name = key.to_ascii_lowercase();
    if let Some(values) = list(raw) {
        return (
            if matches!(name.as_str(), "tags" | "tag" | "标签") {
                FieldType::Tags
            } else {
                FieldType::List
            },
            values,
        );
    }
    let raw = raw.trim();
    let Some(v) = scalar(raw) else {
        return (FieldType::Raw, vec![]);
    };
    let kind = match name.as_str() {
        "tags" | "tag" | "标签" => FieldType::Tags,
        "owner" | "assignee" | "person" | "负责人" => FieldType::Person,
        "status" | "state" | "状态" => FieldType::Status,
        _ if raw.starts_with(['\'', '"']) => FieldType::Text,
        _ if valid_date(raw) => FieldType::Date,
        _ if matches!(raw, "true" | "false") => FieldType::Boolean,
        _ if matches!(raw, "null" | "~" | "Null" | "NULL") => FieldType::Raw,
        _ if numeric(raw) => FieldType::Number,
        _ => FieldType::Text,
    };
    (kind, vec![v])
}

fn numeric(value: &str) -> bool {
    let s = value.trim_start_matches(['-', '+']);
    !matches!(s.as_bytes(),[b'0', c, ..] if c.is_ascii_digit())
        && value.parse::<f64>().is_ok_and(f64::is_finite)
}

fn clean_key(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 128
        && s.chars()
            .all(|c| c.is_alphanumeric() || matches!(c, '_' | '-' | '.' | ' '))
}

impl Properties {
    pub fn parse(s: &str) -> Self {
        let mut result = Self::default();
        let mut lines = s.split_inclusive('\n');
        let Some(first) = lines.next() else {
            return result;
        };
        if first.trim_start_matches('\u{feff}').trim_end() != "---" {
            return result;
        }
        let mut cursor = first.len();
        let mut pending: Option<(&str, usize, usize, String)> = None;
        for line in lines {
            let body = line.trim_end_matches(['\r', '\n']);
            if matches!(body.trim_end(), "---" | "...") {
                if let Some((key, start, end, comment)) = pending.take() {
                    result.insert(s, key, start..end, comment);
                }
                result.body = cursor + line.len();
                return result;
            }
            if !body.trim().is_empty() && !body.trim_start().starts_with('#') {
                let nested = body.starts_with([' ', '\t']) || body.starts_with("- ");
                if nested {
                    if let Some((_, _, end, _)) = &mut pending {
                        *end = cursor + body.len();
                    }
                } else {
                    if let Some((key, start, end, comment)) = pending.take() {
                        result.insert(s, key, start..end, comment);
                    }
                    if let Some((key, rest)) = body.split_once(':') {
                        let offset = cursor + key.len() + 1;
                        let (val, comment) = uncomment(rest);
                        if clean_key(key.trim()) {
                            pending =
                                Some((key.trim(), offset, offset + val.len(), comment.into()));
                        } else {
                            result.issues.insert(key.into());
                        }
                    } else {
                        result.issues.insert(body.into());
                    }
                }
            }
            cursor += line.len();
        }
        Self {
            malformed: true,
            issues: BTreeSet::from(["---".into()]),
            ..Self::default()
        }
    }

    fn insert(&mut self, s: &str, key: &str, range: Range<usize>, comment: String) {
        let raw = &s[range.clone()];
        let (kind, values) = classify(key, raw);
        if self.fields.contains_key(key) || kind == FieldType::Raw {
            self.issues.insert(key.into());
        }
        self.fields.insert(
            key.into(),
            Field {
                kind,
                values,
                raw: raw.trim().to_owned(),
                range,
                comment,
            },
        );
    }

    pub fn value(&self, key: &str) -> String {
        self.fields
            .get(key)
            .map(|f| f.values.join(", "))
            .unwrap_or_default()
    }
    pub fn values(&self, keys: &[&str]) -> Vec<String> {
        keys.iter()
            .filter_map(|k| self.fields.get(*k))
            .flat_map(|f| f.values.iter().cloned())
            .collect()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PropertyError {
    Invalid,
    Ambiguous,
    Malformed,
}

/// Replace only the selected field's value. Never reinterpret a textual
/// identifier as an integer, flatten nested structures, or discard comments.
pub fn set_property(
    markdown: &str,
    key: &str,
    input: &str,
    kind: FieldType,
    confirm: bool,
) -> Result<String, PropertyError> {
    use PropertyError::*;
    let properties = Properties::parse(markdown);
    if properties.malformed {
        return Err(Malformed);
    }
    let key = key.trim();
    if !clean_key(key) || input.contains(['\n', '\r', '\0']) || input.len() > 8192 {
        return Err(Invalid);
    }
    if properties.issues.contains(key) {
        return Err(Ambiguous);
    }
    let old = properties.fields.get(key);
    if let Some(f) = old {
        if f.kind != kind && !confirm {
            return Err(Ambiguous);
        }
        if f.raw.contains('\n') && (f.raw.contains('#') || !f.comment.is_empty()) {
            return Err(Ambiguous);
        }
    }
    let value = match kind {
        FieldType::Date if valid_date(input) => input.to_owned(),
        FieldType::Number if numeric(input) => input.to_owned(),
        FieldType::Text | FieldType::Person | FieldType::Status => {
            serde_json::to_string(input).map_err(|_| Invalid)?
        }
        FieldType::Boolean if matches!(input, "true" | "false") => input.to_owned(),
        FieldType::List | FieldType::Tags => {
            let values = if input.trim().starts_with('[') {
                list(input).ok_or(Invalid)?
            } else {
                input
                    .split([',', '，'])
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(str::to_owned)
                    .collect()
            };
            serde_json::to_string(&values).map_err(|_| Invalid)?
        }
        _ => return Err(Invalid),
    };
    let mut text = markdown.to_string();
    if let Some(field) = old {
        text.replace_range(field.range.clone(), &format!(" {value}"));
    } else {
        let nl = if markdown.contains("\r\n") {
            "\r\n"
        } else {
            "\n"
        };
        let line = format!("{key}: {value}{nl}");
        let bom = usize::from(markdown.starts_with('\u{feff}')) * 3;
        if properties.body == 0 {
            text.insert_str(bom, &format!("---{nl}{line}---{nl}"));
        } else {
            text.insert_str(markdown.find('\n').ok_or(Malformed)? + 1, &line);
        }
    }
    Ok(text)
}
