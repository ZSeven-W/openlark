use super::*;
use crate::model::*;
use std::collections::HashMap;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Row {
    pub locator: String,
    pub text: String,
}

#[derive(Clone, Debug, Default)]
pub struct Status {
    pub source: String,
    pub id: u64,
    pub title: String,
    pub path: String,
    pub owner: String,
    pub date: String,
    pub revision: String,
    pub synced: i64,
    pub count: usize,
    pub error: String,
    pub fixed: bool,
    pub changed: bool,
    pub unchecked: bool,
    pub excluded: bool,
    pub included: bool,
    pub duplicate: bool,
}

impl Status {
    pub fn needs_review(&self) -> bool {
        !self.excluded
            && (self.changed || self.unchecked || self.duplicate || !self.error.is_empty())
    }
}

impl Edition {
    pub(super) fn push(&mut self, loc: String, text: &str) {
        let text = text.trim();
        if text.is_empty() {
            return;
        }
        if self.rows.len() >= MAX_ROWS {
            self.error = "Too many passages. Split this material first.".into();
            return;
        }
        let mut start = 0;
        while start < text.len() && self.rows.len() < MAX_ROWS {
            let end = text[start..]
                .char_indices()
                .nth(640)
                .map(|(n, _)| n + start)
                .unwrap_or(text.len());
            // Keep prose citations at sentence granularity while retaining
            // the original source line/page/cue plus its UTF-8 byte offset.
            let end = if matches!(
                self.kind.as_str(),
                "doc" | "pdf" | "markdown" | "web" | "transcript" | "captions"
            ) {
                let segment = &text[start..end];
                segment
                    .char_indices()
                    .find_map(|(i, ch)| {
                        let next = i + ch.len_utf8();
                        let punctuation = matches!(ch, '。' | '！' | '？')
                            || (matches!(ch, '.' | '!' | '?')
                                && segment[next..].starts_with(char::is_whitespace));
                        punctuation.then_some(start + next)
                    })
                    .unwrap_or(end)
            } else {
                end
            };
            let locator = if start == 0 {
                loc.clone()
            } else {
                format!("{loc}@{start}")
            };
            self.rows.push(Row {
                locator,
                text: text[start..end].trim().to_string(),
            });
            start = end;
        }
        if start < text.len() {
            self.error = "Source too long".into()
        }
    }
    pub(super) fn finalize(&mut self, version: u64) {
        if self.rows.is_empty() && self.error.is_empty() {
            self.error = "No readable text".into()
        }
        if self.rows.iter().map(|r| r.text.len()).sum::<usize>() > MAX_INDEX {
            self.rows.clear();
            self.error = "Text limit exceeded".into()
        }
        let input =
            serde_json::to_string(&(&self.kind, &self.rows, &self.file)).unwrap_or_default();
        self.revision = format!("{}-{}", version, digest(&input));
    }
}

pub(super) struct Docs<'a> {
    s: &'a WorkspaceSnapshot,
    meta: HashMap<u64, &'a DocMeta>,
    bodies: HashMap<u64, &'a DocContent>,
    sheets: HashMap<u64, &'a SheetWorkbook>,
    bases: HashMap<u64, &'a BaseTable>,
    slides: HashMap<u64, &'a SlideDeck>,
    boards: HashMap<u64, &'a WhiteboardDoc>,
}

impl<'a> Docs<'a> {
    pub(super) fn new(s: &'a WorkspaceSnapshot, w: u64) -> Self {
        let mut meta = HashMap::new();
        let mut ids = BTreeSet::new();
        if work(s, w) {
            for d in &s.docs {
                if !ids.insert(d.id) {
                    meta.remove(&d.id);
                } else if d.workspace_id == w && d.id > 0 && !d.trashed {
                    meta.insert(d.id, d);
                }
            }
        }
        Self {
            s,
            meta,
            bodies: s.doc_contents.iter().map(|d| (d.doc_id, d)).collect(),
            sheets: s.sheets.iter().map(|d| (d.doc_id, d)).collect(),
            bases: s.bases.iter().map(|d| (d.doc_id, d)).collect(),
            slides: s.slides.iter().map(|d| (d.doc_id, d)).collect(),
            boards: s.boards.iter().map(|d| (d.doc_id, d)).collect(),
        }
    }
    fn path(&self, d: &DocMeta) -> Option<String> {
        let mut labels = vec![d.title.as_str()];
        let mut parent = d.parent_id;
        while let Some(id) = parent {
            if labels.len() > 96 {
                return None;
            }
            let p = self.meta.get(&id)?;
            if p.kind != "folder" {
                return None;
            }
            labels.push(&p.title);
            parent = p.parent_id;
        }
        labels.reverse();
        Some(labels.join("/"))
    }
    pub(super) fn available(&self, id: u64) -> Option<(&DocMeta, String)> {
        let meta = *self.meta.get(&id)?;
        if meta.kind == "folder" {
            return None;
        }
        Some((meta, self.path(meta)?))
    }
    pub(super) fn entry(&self, id: u64) -> Option<Edition> {
        let (meta, path) = self.available(id)?;
        let mut v = Edition {
            kind: meta.kind.clone(),
            owner: meta.creator_name.clone(),
            date: meta.updated_at.clone(),
            path,
            ..Default::default()
        };
        let version = match meta.kind.as_str() {
            "doc" => {
                let d = self.bodies.get(&id)?;
                for (line, text) in d.markdown.lines().enumerate() {
                    v.push(format!("line:{line}"), text)
                }
                if let Some(c) = &d.callout {
                    v.push("callout".into(), c)
                }
                d.revision
            }
            "sheet" => {
                let d = self.sheets.get(&id)?;
                for (i, sheet) in d.sheets.iter().enumerate() {
                    let headings = sheet
                        .cells
                        .iter()
                        .filter(|c| c.row == 0)
                        .map(|c| (c.col, crate::formats::display_value(self.s, id, c)))
                        .collect::<HashMap<_, _>>();
                    let row_names = sheet
                        .cells
                        .iter()
                        .filter(|c| c.col == 0)
                        .map(|c| (c.row, crate::formats::display_value(self.s, id, c)))
                        .collect::<HashMap<_, _>>();
                    for cell in &sheet.cells {
                        let value = crate::formats::display_value(self.s, id, cell);
                        if value.trim().is_empty() {
                            continue;
                        }
                        let label = if cell.col != 0 {
                            row_names.get(&cell.row).copied().unwrap_or("")
                        } else {
                            ""
                        };
                        let header = if cell.row != 0 {
                            headings.get(&cell.col).copied().unwrap_or("")
                        } else {
                            ""
                        };
                        let body = format!(
                            "{} {} {} {}: {}",
                            sheet.title, cell.a1, label, header, value
                        );
                        v.push(format!("cell:{i}:{}:{}", cell.row, cell.col), &body);
                    }
                }
                d.revision
            }
            "base" => {
                let d = self.bases.get(&id)?;
                for r in &d.records {
                    v.push(
                        format!("record:{}", r.id),
                        &format!(
                            "{} • {} • {} • {} • {}% • {}",
                            r.title,
                            r.owner,
                            r.status.label(),
                            r.priority,
                            r.progress,
                            r.due_date
                        ),
                    )
                }
                d.revision
            }
            "slides" => {
                let d = self.slides.get(&id)?;
                for (i, slide) in d.pages.iter().enumerate() {
                    let body = std::iter::once(&slide.title)
                        .chain([&slide.subtitle, &slide.notes])
                        .chain(slide.bullets.iter())
                        .chain(slide.elements.iter().flat_map(|e| [&e.title, &e.body]))
                        .filter(|v| !v.is_empty())
                        .cloned()
                        .collect::<Vec<_>>()
                        .join(" · ");
                    v.push(format!("slide:{i}"), &body)
                }
                d.revision
            }
            "board" | "whiteboard" => {
                let d = self.boards.get(&id)?;
                for n in &d.nodes {
                    v.push(format!("node:{}", n.id), &n.label)
                }
                d.revision
            }
            _ => return None,
        };
        v.finalize(version);
        Some(v)
    }
    pub(super) fn for_source(&self, src: &Source, book: &Book) -> Option<(String, Edition, bool)> {
        let (name, current) = if src.doc_id > 0 {
            let (meta, path) = self.available(src.doc_id)?;
            if book.excludes(&path) {
                return None;
            }
            (meta.title.clone(), self.entry(src.doc_id)?)
        } else {
            let f = src.revisions.last()?;
            if book.excludes(&f.path) {
                return None;
            }
            (src.title.clone(), f.clone())
        };
        let Some(pin) = &src.pinned else {
            return Some((name, current, false));
        };
        let value = src.revisions.iter().find(|v| &v.revision == pin)?.clone();
        if book.excludes(&value.path) {
            return None;
        }
        let changed = value.revision != current.revision;
        Some((name, value, changed))
    }
}

pub(super) fn live(s: &WorkspaceSnapshot, w: u64, id: u64) -> Option<Edition> {
    Docs::new(s, w).entry(id)
}

/// Workspace-scoped document picker; excludes invalid and trashed ancestors.
pub fn catalog(s: &WorkspaceSnapshot, w: u64) -> Vec<(u64, String)> {
    let docs = Docs::new(s, w);
    let mut out = s
        .docs
        .iter()
        .filter_map(|d| docs.available(d.id).map(|(_, path)| (d.id, path)))
        .collect::<Vec<_>>();
    out.sort_by(|a, b| a.1.cmp(&b.1).then(a.0.cmp(&b.0)));
    out
}

pub fn inspect(s: &WorkspaceSnapshot, w: u64, book: &Book) -> Vec<Status> {
    let docs = Docs::new(s, w);
    let mut seen = BTreeSet::new();
    book.sources
        .iter()
        .map(|src| {
            let mut row = Status {
                source: src.id.clone(),
                id: src.doc_id,
                title: src.title.clone(),
                included: src.included,
                fixed: src.pinned.is_some(),
                synced: src.synced,
                ..Default::default()
            };
            if let Some((title, item, changed)) = docs.for_source(src, book) {
                row.title = title;
                row.path = item.path;
                row.revision = item.revision;
                row.owner = item.owner;
                row.date = item.date;
                row.count = item.rows.len();
                row.error = item.error;
                row.changed = changed;
                row.unchecked =
                    src.doc_id > 0 && !row.fixed && row.revision != src.checked_revision;
                row.duplicate = !seen.insert(row.revision.clone());
            } else {
                let path = if src.doc_id == 0 {
                    src.revisions.last().map(|x| x.path.clone())
                } else {
                    docs.available(src.doc_id).map(|(_, p)| p)
                };
                row.excluded = path.is_some_and(|p| book.excludes(&p));
                if !row.excluded {
                    row.title.clear();
                    row.error = "Source unavailable".into();
                }
            }
            row
        })
        .collect()
}

pub fn paragraph(
    s: &WorkspaceSnapshot,
    w: u64,
    notebook: &str,
    e: &Evidence,
) -> Option<(Edition, usize)> {
    let candidate = query::resolve(s, w, notebook, e)?;
    let at = candidate.rows.iter().position(|r| r.locator == e.locator)?;
    Some((candidate, at))
}
