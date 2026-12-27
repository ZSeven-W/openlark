use super::{graph::Graph, Index, Page};
use crate::{project, WorkspaceSnapshot};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub struct Saved {
    pub queries: BTreeMap<String, String>,
    pub ignored: BTreeSet<String>,
}
impl Saved {
    fn namespace(space: u64) -> String {
        format!("workspace-{space}")
    }
    pub fn read(s: &WorkspaceSnapshot, space: u64) -> Self {
        s.projects
            .get("knowledge")
            .and_then(|v| v.get(Self::namespace(space)))
            .and_then(|v| serde_json::from_value(v.clone()).ok())
            .unwrap_or_default()
    }
    pub fn save(&self, s: &mut WorkspaceSnapshot, space: u64) -> bool {
        let data = s
            .projects
            .entry("knowledge".to_owned())
            .or_insert_with(|| serde_json::json!({}));
        let Some(object) = data.as_object_mut() else {
            return false;
        };
        object.insert(Self::namespace(space), serde_json::json!(self));
        true
    }
}

#[derive(Clone, Debug, Default)]
pub struct Query {
    pub folder: String,
    pub tags: Vec<String>,
    pub properties: Vec<(String, String)>,
    pub completion: Option<bool>,
    pub backlink: String,
    pub since: String,
    pub until: String,
    pub contains: Vec<String>,
    pub due_week: bool,
}

pub fn week() -> (String, String) {
    use chrono::{Datelike, Days};
    let now = chrono::Local::now().date_naive();
    let monday = now - Days::new(now.weekday().num_days_from_monday() as u64);
    (monday.to_string(), (monday + Days::new(6)).to_string())
}
fn words(input: &str) -> Option<Vec<String>> {
    let mut result = vec![];
    let mut token = String::new();
    let mut quote = false;
    for c in input.chars() {
        if c == '"' {
            quote = !quote;
        } else if !quote && c.is_whitespace() {
            if !token.is_empty() {
                result.push(std::mem::take(&mut token));
            }
        } else {
            token.push(c)
        }
    }
    if quote {
        return None;
    }
    if !token.is_empty() {
        result.push(token);
    }
    Some(result)
}

impl Query {
    /// Terms combine using AND. Literal strings can contain spaces if quoted.
    pub fn parse(input: &str) -> Option<Self> {
        let mut q = Self::default();
        for word in words(input)? {
            let Some((k, v)) = word.split_once(':') else {
                if let Some(tag) = word.strip_prefix('#') {
                    q.tags.push(tag.to_owned())
                } else {
                    q.contains.push(word.to_lowercase())
                }
                continue;
            };
            if v.is_empty() {
                return None;
            }
            match k {
                "path" => q.folder = v.trim_matches('/').to_lowercase(),
                "tag" => q.tags.push(v.trim_start_matches('#').into()),
                "task" => {
                    q.completion = Some(match v {
                        "done" => true,
                        "open" => false,
                        _ => return None,
                    })
                }
                "backlink" | "links" => q.backlink = v.into(),
                "since" if super::properties::valid_date(v) => q.since = v.into(),
                "until" if super::properties::valid_date(v) => q.until = v.into(),
                "since" | "until" => return None,
                "due" if v == "week" => q.due_week = true,
                _ => q.properties.push((k.to_owned(), v.to_lowercase())),
            }
        }
        Some(q)
    }
    pub fn matches(&self, p: &Page<'_>, index: &Index<'_>, g: &Graph) -> bool {
        let props = &p.doc.properties;
        if !self.folder.is_empty()
            && !p
                .path
                .to_lowercase()
                .starts_with(&format!("{}/", self.folder))
        {
            return false;
        }
        let updated = p.meta.updated_at.get(..10).unwrap_or(&p.meta.updated_at);
        if (!self.since.is_empty() && updated < self.since.as_str())
            || (!self.until.is_empty() && updated > self.until.as_str())
        {
            return false;
        }
        if self.tags.iter().any(|t| {
            !p.doc
                .tags
                .iter()
                .any(|tag| tag.trim_start_matches('#').eq_ignore_ascii_case(t))
        }) {
            return false;
        }
        if self.properties.iter().any(|(field, v)| {
            !props
                .fields
                .get(field)
                .is_some_and(|f| f.values.iter().any(|item| item.to_lowercase() == *v))
        }) {
            return false;
        }
        if !self.backlink.is_empty() {
            let Ok(to) = index.lookup(p.meta.id, &self.backlink) else {
                return false;
            };
            if !g.edges.iter().any(|e| e.from == p.meta.id && e.to == to) {
                return false;
            }
        }
        if self.due_week {
            let due = date(p);
            let (first, last) = week();
            if due < first || due > last {
                return false;
            }
        }
        if let Some(done) = self.completion {
            let status = status(p);
            let is_done = matches!(
                status.to_lowercase().as_str(),
                "done" | "complete" | "completed" | "closed" | "已完成" | "完成"
            );
            let checked = if done {
                p.doc.done_tasks
            } else {
                p.doc.open_tasks
            };
            // Explicit status controls the note row. Without a status, query the checkboxes.
            if (status.is_empty() && checked == 0) || (!status.is_empty() && is_done != done) {
                return false;
            }
        }
        if self.contains.is_empty() {
            return true;
        }
        let hay = format!("{} {}", p.path, p.text).to_lowercase();
        self.contains.iter().all(|needle| hay.contains(needle))
    }
}
pub fn date(p: &Page<'_>) -> String {
    let props = &p.doc.properties;
    props
        .values(&["due", "date", "截止日期", "日期"])
        .into_iter()
        .next()
        .unwrap_or_default()
}
pub fn status(p: &Page<'_>) -> String {
    p.doc
        .properties
        .values(&["status", "状态", "state"])
        .into_iter()
        .next()
        .unwrap_or_default()
}

pub fn preview(
    snapshot: &WorkspaceSnapshot,
    space: u64,
    name: &str,
    index: &Index<'_>,
    graph: &Graph,
) -> Option<Vec<u64>> {
    let q = Saved::read(snapshot, space);
    let query = Query::parse(q.queries.get(name)?)?;
    Some(
        index
            .pages
            .iter()
            .filter(|(_, p)| p.meta.kind == "doc" && query.matches(p, index, graph))
            .map(|(id, _)| *id)
            .collect(),
    )
}

pub fn create_note(
    snapshot: &mut WorkspaceSnapshot,
    space: u64,
    from: u64,
    name: &str,
) -> Option<u64> {
    let name = name.trim();
    if name.is_empty()
        || name.starts_with('.')
        || name.len() > 320
        || name.contains(['/', '\\', '#', '[', ']', '|', '\n', '\r', '\0'])
    {
        return None;
    }
    let index = Index::new(snapshot, space);
    let parent = index.pages.get(&from)?.meta.parent_id;
    if index.pages.values().any(|p| {
        p.meta.parent_id == parent
            && super::stem(&p.meta.title).eq_ignore_ascii_case(super::stem(name))
    }) {
        return None;
    }
    let id = project::add_note(snapshot, parent, name, "");
    snapshot.docs.iter_mut().find(|d| d.id == id)?.workspace_id = space;
    Some(id)
}
