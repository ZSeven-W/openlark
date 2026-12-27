//! Read a deliberately declarative subset of Bases. Unknown expressions are
//! preserved in the source document. No scripts or formula evaluators run.
use super::{
    properties::{scalar, uncomment},
    Page,
};

#[derive(Clone, Debug, Default)]
pub struct BaseSpec {
    pub name: String,
    pub columns: Vec<String>,
    pub warnings: Vec<String>,
    pub limit: Option<usize>,
    filters: Vec<Expr>,
}
#[derive(Clone, Debug)]
enum Expr {
    Every(Vec<Expr>),
    Any(Vec<Expr>),
    Not(Vec<Expr>),
    Folder(String),
    Tag(String),
    Compare(String, String, String),
}

fn unquote(s: &str) -> Option<String> {
    scalar(s.trim())
}
fn key(s: &str) -> Option<String> {
    let s = s.trim().strip_prefix("note.").unwrap_or(s.trim());
    if s.is_empty()
        || s.starts_with("formula.")
        || !s
            .chars()
            .all(|c| c.is_alphanumeric() || matches!(c, '.' | '_' | '-' | ' '))
    {
        return None;
    }
    Some(s.into())
}

impl Expr {
    fn parse(s: &str) -> Option<Self> {
        let expr = unquote(s)?;
        let expr = expr.trim();
        for (prefix, maker) in [
            ("file.inFolder(", Self::Folder as fn(String) -> Self),
            ("file.hasTag(", Self::Tag),
        ] {
            if let Some(arg) = expr.strip_prefix(prefix).and_then(|s| s.strip_suffix(')')) {
                return unquote(arg).map(maker);
            }
        }
        for op in ["==", "!=", ">=", "<=", ">", "<"] {
            if let Some((a, b)) = expr.split_once(op) {
                let val = unquote(b)?;
                if b.contains(['(', ')', '&', '|']) {
                    return None;
                }
                return Some(Self::Compare(key(a)?, op.into(), val));
            }
        }
        None
    }
    fn matches(&self, p: &Page<'_>) -> bool {
        match self {
            Self::Any(items) => items.iter().any(|e| e.matches(p)),
            Self::Every(items) => items.iter().all(|e| e.matches(p)),
            Self::Not(items) => !items.iter().any(|e| e.matches(p)),
            Self::Folder(f) => p.path.starts_with(&format!("{}/", f.trim_matches('/'))),
            Self::Tag(t) => p
                .doc
                .tags
                .iter()
                .any(|tag| tag.trim_start_matches('#') == t.trim_start_matches('#')),
            Self::Compare(k, op, b) => {
                let a = column(p, k);
                let ord = if let (Ok(left), Ok(right)) = (a.parse::<f64>(), b.parse::<f64>()) {
                    left.total_cmp(&right)
                } else {
                    a.cmp(b)
                };
                match op.as_str() {
                    "==" => a == *b,
                    "!=" => a != *b,
                    ">" => ord.is_gt(),
                    "<" => ord.is_lt(),
                    ">=" => !ord.is_lt(),
                    "<=" => !ord.is_gt(),
                    _ => false,
                }
            }
        }
    }
}
pub fn column(p: &Page<'_>, key: &str) -> String {
    match key {
        "file.name" => p.meta.title.clone(),
        "file.path" => p.path.clone(),
        "file.folder" => p
            .path
            .rsplit_once('/')
            .map(|a| a.0)
            .unwrap_or_default()
            .to_owned(),
        "file.ext" => "md".to_owned(),
        "file.ctime" => p.meta.created_at.clone(),
        "file.mtime" => p.meta.updated_at.clone(),
        "file.tags" => p.doc.tags.join(", "),
        s => p.doc.properties.value(s.strip_prefix("note.").unwrap_or(s)),
    }
}

impl BaseSpec {
    pub fn matches(&self, page: &Page<'_>) -> bool {
        page.meta.kind == "doc"
            && !page.path.ends_with(".base")
            && self.filters.iter().all(|e| e.matches(page))
    }
}
#[derive(Clone)]
struct Line {
    indent: usize,
    text: String,
}
fn filters(lines: &[Line], depth: usize) -> Option<Vec<Expr>> {
    if depth > 12 || lines.is_empty() {
        return None;
    }
    let mut i = 0;
    let first = lines[0].indent;
    let mut out = Vec::new();
    while i < lines.len() {
        let line = &lines[i];
        if line.indent != first {
            return None;
        }
        let token = line.text.strip_prefix("- ").unwrap_or(&line.text).trim();
        i += 1;
        if matches!(token, "or:" | "and:" | "not:") {
            let next = i;
            while i < lines.len() && lines[i].indent > first {
                i += 1
            }
            let group = filters(&lines[next..i], depth + 1)?;
            out.push(match token {
                "or:" => Expr::Any(group),
                "and:" => Expr::Every(group),
                _ => Expr::Not(group),
            });
        } else {
            out.push(Expr::parse(token)?);
        }
    }
    Some(out)
}
fn until(lines: &[Line], offset: usize) -> usize {
    let mut end = offset + 1;
    while end < lines.len() && lines[end].indent > lines[offset].indent {
        end += 1;
    }
    end
}

pub fn parse_base(text: &str) -> Result<BaseSpec, String> {
    if text.len() > 2 * 1024 * 1024 {
        return Err("Base too large".into());
    }
    let lines = text
        .lines()
        .filter_map(|line| {
            let body = uncomment(line).0;
            if body.trim().is_empty() {
                None
            } else {
                Some(Line {
                    indent: body.len() - body.trim_start().len(),
                    text: body.trim().to_string(),
                })
            }
        })
        .collect::<Vec<_>>();
    let mut spec = BaseSpec::default();
    let mut i = 0;
    let mut has_table = false;
    let mut in_views = false;
    let mut skip_view = false;
    while i < lines.len() {
        let current = &lines[i];
        let line = current.text.as_str();
        if current.indent == 0 {
            in_views = line == "views:";
            skip_view = false;
        }
        if line == "views:" {
            i += 1;
            continue;
        }
        if in_views && line.starts_with("- type:") {
            let typ = line[7..].trim();
            skip_view = has_table || unquote(typ).as_deref() != Some("table");
            if skip_view {
                spec.warnings
                    .push(format!("View retained in source: {typ}"));
            } else {
                has_table = true
            }
            i += 1;
            continue;
        }
        if skip_view {
            i += 1;
            continue;
        }
        if line == "filters:" {
            let end = until(&lines, i);
            if let Some(terms) = filters(&lines[i + 1..end], 0) {
                spec.filters.extend(terms);
            } else {
                // An unsupported filter must never silently broaden a view.
                spec.filters.push(Expr::Any(vec![]));
                spec.warnings
                    .push("Unsupported filter. Open original to revise".into());
            }
            i = end;
            continue;
        }
        if in_views {
            if let Some(rest) = line.strip_prefix("name:") {
                spec.name = unquote(rest).unwrap_or_default();
            } else if let Some(rest) = line.strip_prefix("limit:") {
                spec.limit = rest.trim().parse().ok();
            } else if let Some(rest) = line.strip_prefix("order:") {
                let end = until(&lines, i);
                let inline = rest
                    .trim()
                    .strip_prefix('[')
                    .and_then(|x| x.strip_suffix(']'));
                let names = if let Some(list) = inline {
                    list.split(',').collect::<Vec<_>>()
                } else {
                    lines[i + 1..end]
                        .iter()
                        .map(|item| item.text.trim_start_matches("- "))
                        .collect()
                };
                for col in names {
                    if let Some(k) = unquote(col).and_then(|k| key(&k)) {
                        spec.columns.push(k);
                    } else {
                        spec.warnings.push(format!("Unsupported column: {col}"))
                    }
                }
                i = end;
                continue;
            } else {
                spec.warnings.push(format!(
                    "View option retained: {}",
                    line.split(':').next().unwrap_or("")
                ));
                i = until(&lines, i);
                continue;
            }
        } else {
            spec.warnings.push(format!(
                "Section retained: {}",
                line.split(':').next().unwrap_or("")
            ));
            i = until(&lines, i);
            continue;
        }
        i += 1;
    }
    if !has_table {
        spec.warnings.push("No supported table view".into());
        spec.filters.push(Expr::Any(vec![]));
    }
    if spec.columns.is_empty() {
        spec.columns.push("file.name".into());
    }
    Ok(spec)
}
