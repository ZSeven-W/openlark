//! Scoped, permission-aware note index shared by native and Web hosts.
//! Only authorized content belonging to this workspace enters the index.
pub mod bases;
pub mod canvas;
pub mod graph;
pub mod links;
pub mod properties;
pub mod query;
pub mod repair;

use crate::{DocMeta, WorkspaceSnapshot};
use links::{Link, Parsed};
use std::borrow::Cow;
use std::collections::{BTreeMap, BTreeSet};
use std::ops::Range;

pub struct Page<'a> {
    pub meta: &'a DocMeta,
    pub path: String,
    pub text: Cow<'a, str>,
    pub doc: Parsed,
    pub aliases: Vec<String>,
}

#[derive(Default)]
pub struct Index<'a> {
    pub pages: BTreeMap<u64, Page<'a>>,
    names: BTreeMap<String, BTreeSet<u64>>,
    paths: BTreeMap<String, BTreeSet<u64>>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Hit {
    pub id: u64,
    pub line: usize,
    pub range: Range<usize>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Issue {
    Unavailable,
    Ambiguous,
    MissingAnchor,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Suggestion {
    pub id: u64,
    pub path: String,
    pub anchor: String,
    pub line: usize,
}
impl Suggestion {
    pub fn target(&self) -> String {
        if self.anchor.is_empty() {
            self.path.clone()
        } else {
            format!("{}#{}", self.path, self.anchor)
        }
    }
}

pub(crate) fn stem(name: &str) -> &str {
    if name
        .get(name.len().saturating_sub(3)..)
        .is_some_and(|s| s.eq_ignore_ascii_case(".md"))
    {
        &name[..name.len() - 3]
    } else {
        name
    }
}

fn resolve_path(from: &str, target: &str) -> Option<String> {
    let cleaned = target.replace('\\', "/");
    let mut stack = if cleaned.starts_with("./") || cleaned.starts_with("../") {
        from.split('/')
            .rev()
            .skip(1)
            .collect::<Vec<_>>()
            .into_iter()
            .rev()
            .collect()
    } else {
        vec![]
    };
    for part in cleaned.split('/') {
        match part {
            "" | "." => {}
            ".." => {
                stack.pop()?;
            }
            p => stack.push(p),
        }
    }
    Some(stem(&stack.join("/")).to_lowercase())
}

fn index_text(s: &WorkspaceSnapshot, id: u64) -> String {
    if let Some(board) = s.boards.iter().find(|b| b.doc_id == id) {
        return board
            .nodes
            .iter()
            .map(|n| n.label.as_str())
            .collect::<Vec<_>>()
            .join("\n");
    }
    if let Some(deck) = s.slides.iter().find(|d| d.doc_id == id) {
        return deck
            .pages
            .iter()
            .flat_map(|p| {
                std::iter::once(p.title.as_str())
                    .chain([p.subtitle.as_str(), p.notes.as_str()])
                    .chain(p.bullets.iter().map(String::as_str))
                    .chain(
                        p.elements
                            .iter()
                            .flat_map(|e| [e.title.as_str(), e.body.as_str()]),
                    )
            })
            .collect::<Vec<_>>()
            .join("\n");
    }
    if let Some(base) = s.bases.iter().find(|d| d.doc_id == id) {
        return base
            .records
            .iter()
            .map(|r| r.title.as_str())
            .collect::<Vec<_>>()
            .join("\n");
    }
    if let Some(workbook) = s.sheets.iter().find(|d| d.doc_id == id) {
        return workbook
            .sheets
            .iter()
            .flat_map(|sheet| {
                sheet
                    .cells
                    .iter()
                    .filter(|c| c.raw.contains("[["))
                    .map(|c| c.raw.as_str())
            })
            .collect::<Vec<_>>()
            .join("\n");
    }
    String::new()
}

impl<'a> Index<'a> {
    pub fn new(s: &'a WorkspaceSnapshot, workspace: u64) -> Self {
        Self::scoped(s, workspace, |_| true)
    }
    pub fn scoped(s: &'a WorkspaceSnapshot, workspace: u64, allowed: impl Fn(u64) -> bool) -> Self {
        let docs = s
            .docs
            .iter()
            .filter(|m| !m.trashed && m.workspace_id == workspace && allowed(m.id))
            .map(|m| (m.id, m))
            .collect::<BTreeMap<_, _>>();
        let contents = s
            .doc_contents
            .iter()
            .map(|c| (c.doc_id, c.markdown.as_str()))
            .collect::<BTreeMap<_, _>>();
        let mut index = Self::default();
        for meta in docs.values().filter(|d| d.kind != "folder") {
            let mut parts = vec![meta.title.as_str()];
            let mut parent = meta.parent_id;
            let mut seen = BTreeSet::from([meta.id]);
            while let Some(id) = parent {
                let Some(folder) = docs
                    .get(&id)
                    .filter(|d| d.kind == "folder" && seen.insert(id))
                else {
                    break;
                };
                parts.push(&folder.title);
                parent = folder.parent_id;
            }
            if parent.is_some()
                || parts
                    .iter()
                    .any(|p| p.starts_with('.') || p.trim().is_empty())
            {
                continue;
            }
            parts.reverse();
            let path = parts.join("/");
            let text = contents
                .get(&meta.id)
                .map(|s| Cow::Borrowed(*s))
                .unwrap_or_else(|| Cow::Owned(index_text(s, meta.id)));
            let doc = links::parse(&text);
            let aliases = doc.properties.values(&["alias", "aliases", "别名"]);
            index
                .paths
                .entry(stem(&path).to_lowercase())
                .or_default()
                .insert(meta.id);
            for name in std::iter::once(&meta.title).chain(aliases.iter()) {
                index
                    .names
                    .entry(stem(name).to_lowercase())
                    .or_default()
                    .insert(meta.id);
            }
            // Import strips recognized extensions from editable artifacts. Keep
            // their file spellings linkable without weakening duplicate checks.
            let extensions: &[&str] = match meta.kind.as_str() {
                "board" | "whiteboard" => &["canvas"],
                "sheet" => &["csv", "tsv", "xlsx"],
                "slides" => &["pptx"],
                _ => &[],
            };
            for extension in extensions {
                index
                    .paths
                    .entry(format!("{}.{}", path.to_lowercase(), extension))
                    .or_default()
                    .insert(meta.id);
                index
                    .names
                    .entry(format!("{}.{}", meta.title.to_lowercase(), extension))
                    .or_default()
                    .insert(meta.id);
            }
            index.pages.insert(
                meta.id,
                Page {
                    meta,
                    path,
                    text,
                    doc,
                    aliases,
                },
            );
        }
        index
    }

    pub fn lookup(&self, from: u64, target: &str) -> Result<u64, Issue> {
        let source = self.pages.get(&from).ok_or(Issue::Unavailable)?;
        if target.is_empty() {
            return Ok(from);
        }
        let key = resolve_path(&source.path, target).ok_or(Issue::Unavailable)?;
        let set = if target.contains('/') || target.contains('\\') {
            self.paths.get(&key)
        } else {
            self.names.get(&key)
        };
        let ids = set.ok_or(Issue::Unavailable)?;
        if ids.len() != 1 {
            return Err(Issue::Ambiguous);
        }
        ids.first().copied().ok_or(Issue::Unavailable)
    }

    pub fn hit(&self, id: u64, anchor: &str) -> Result<Hit, Issue> {
        let page = self.pages.get(&id).ok_or(Issue::Unavailable)?;
        let mut hit = Hit {
            id,
            line: 0,
            range: page.doc.properties.body..page.text.len(),
        };
        for part in anchor.split('#').filter(|s| !s.trim().is_empty()) {
            let normalized = part.trim().to_lowercase();
            let mut matching = page.doc.anchors.iter().filter(|a| {
                a.key.to_lowercase() == normalized && hit.range.contains(&a.name.start)
            });
            let a = matching.next().ok_or(Issue::MissingAnchor)?;
            if matching.next().is_some() {
                return Err(Issue::Ambiguous);
            }
            hit = Hit {
                id,
                line: a.line,
                range: a.range.clone(),
            };
        }
        Ok(hit)
    }

    pub fn resolve(&self, from: u64, link: &Link) -> Result<Hit, Issue> {
        self.hit(self.lookup(from, &link.target)?, &link.anchor)
    }

    pub fn suggest(&self, from: u64, typed: &str, limit: usize) -> Vec<Suggestion> {
        let needle = typed.trim().to_lowercase();
        let (query, anchor) = needle
            .split_once('#')
            .map_or((needle.as_str(), None), |(q, a)| (q, Some(a)));
        let mut items = vec![];
        for (&id, page) in &self.pages {
            if query.is_empty() && anchor.is_some() && from != id {
                continue;
            }
            let path = page.path.to_lowercase();
            let name = page.meta.title.to_lowercase();
            let matched = path.contains(query)
                || page
                    .aliases
                    .iter()
                    .any(|a| a.to_lowercase().contains(query));
            let score = if query == name || query == path {
                0
            } else if name.starts_with(query) {
                1
            } else {
                2
            };
            if matched && anchor.is_none() {
                items.push((
                    score,
                    Suggestion {
                        id,
                        path: page.path.clone(),
                        anchor: String::new(),
                        line: 0,
                    },
                ));
            }
            if let Some(sub) = anchor {
                if !matched {
                    continue;
                }
                for item in &page.doc.anchors {
                    if item.key.to_lowercase().contains(sub) {
                        items.push((
                            score,
                            Suggestion {
                                id,
                                path: page.path.clone(),
                                anchor: item.key.clone(),
                                line: item.line,
                            },
                        ));
                    }
                }
            }
        }
        items.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.path.cmp(&b.1.path)));
        items
            .into_iter()
            .take(limit)
            .map(|(_, mut s)| {
                // Root names can collide with a nested title. Prefix root with /
                // to explicitly request only the root object.
                if !s.path.contains('/') && self.lookup(from, &s.path) != Ok(s.id) {
                    s.path.insert(0, '/');
                }
                s
            })
            .collect()
    }

    pub fn preview(&self, hit: &Hit) -> String {
        let mut result = String::new();
        self.expand(hit, &mut Vec::new(), &mut 24, &mut result);
        result
    }
    fn expand(
        &self,
        hit: &Hit,
        stack: &mut Vec<(u64, usize)>,
        budget: &mut usize,
        out: &mut String,
    ) {
        fn append(out: &mut String, s: &str) {
            let remaining = 4096usize.saturating_sub(out.len());
            if remaining > 0 {
                out.push_str(&s[..s.floor_char_boundary(remaining.min(s.len()))]);
            }
        }
        if stack.len() >= 4 || *budget == 0 || stack.contains(&(hit.id, hit.range.start)) {
            append(out, "⟲ …");
            return;
        }
        let Some(page) = self.pages.get(&hit.id) else {
            return;
        };
        if page.text.get(hit.range.clone()).is_none() {
            return;
        }
        stack.push((hit.id, hit.range.start));
        *budget -= 1;
        let mut pos = hit.range.start;
        for link in
            page.doc.links.iter().filter(|l| {
                l.embed && l.range.start >= hit.range.start && l.range.end <= hit.range.end
            })
        {
            append(out, &page.text[pos..link.range.start]);
            if out.len() >= 4096 {
                break;
            }
            match self.resolve(hit.id, link) {
                Ok(sub) => self.expand(&sub, stack, budget, out),
                Err(_) => append(out, "[—]"),
            }
            pos = link.range.end;
        }
        append(out, &page.text[pos..hit.range.end]);
        stack.pop();
    }
}

pub fn inbox(snapshot: &WorkspaceSnapshot) -> Vec<(u64, String, String)> {
    let mut result = vec![];
    for space in &snapshot.workspaces {
        let index = Index::new(snapshot, space.id);
        for (id, p) in &index.pages {
            for link in &p.doc.links {
                if !link.target.starts_with('?') && index.resolve(*id, link).is_err() {
                    result.push((
                        *id,
                        format!("wiki-{id}-{}", link.range.start),
                        format!("{} → {}", p.meta.title, &p.text[link.range.clone()]),
                    ));
                }
            }
        }
    }
    result
}

#[cfg(test)]
mod tests;
