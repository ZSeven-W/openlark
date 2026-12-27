//! Previewable, conflict-checked knowledge edits. An undo operation is a new
//! write against the exact post-edit values, never a whole-snapshot restore.
use super::{graph::Mention, links, Index, Issue};
use crate::{project, BaseTable, SlideDeck, WhiteboardDoc, WorkspaceSnapshot};
use std::collections::BTreeMap;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Error {
    Missing,
    Ambiguous,
    Invalid,
    Stale,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Name {
    title: String,
    parent: Option<u64>,
    location: String,
}
#[derive(Clone, Debug, PartialEq)]
enum Data {
    Name(Name),
    Markdown(String),
    Slides(SlideDeck),
    Base(BaseTable),
    Board(WhiteboardDoc),
}

#[derive(Clone, Debug)]
struct Write {
    id: u64,
    before: Data,
    after: Data,
}
#[derive(Clone, Debug, Default)]
pub struct Plan {
    writes: Vec<Write>,
    pub affected: BTreeMap<u64, usize>,
    pub uncertain: Vec<u64>,
    pub summary: String,
    space: u64,
}

fn name(s: &WorkspaceSnapshot, id: u64) -> Result<Name, Error> {
    let d = s
        .docs
        .iter()
        .find(|d| d.id == id && !d.trashed)
        .ok_or(Error::Missing)?;
    Ok(Name {
        title: d.title.clone(),
        parent: d.parent_id,
        location: d.location.clone(),
    })
}

impl Plan {
    fn write(&mut self, id: u64, before: Data, after: Data, count: usize) {
        if before != after {
            self.writes.push(Write { id, before, after });
            *self.affected.entry(id).or_default() += count;
        }
    }
    pub fn is_empty(&self) -> bool {
        self.writes.is_empty()
    }
    pub fn apply(self, s: &mut WorkspaceSnapshot) -> Result<Self, Error> {
        // Check all touched objects before changing even one.
        for w in &self.writes {
            let id = w.id;
            if !s
                .docs
                .iter()
                .any(|d| d.id == id && d.workspace_id == self.space && !d.trashed)
                || project::path(s, id).is_empty()
            {
                return Err(Error::Missing);
            }
            let valid = match &w.before {
                Data::Name(n) => name(s, id)? == *n,
                Data::Markdown(v) => s
                    .doc_contents
                    .iter()
                    .any(|d| d.doc_id == id && d.markdown == *v),
                Data::Slides(v) => s.slides.contains(v),
                Data::Board(v) => s.boards.contains(v),
                Data::Base(v) => s.bases.contains(v),
            };
            if !valid {
                return Err(Error::Stale);
            }
            if let Data::Name(next) = &w.after {
                validate_destination(s, self.space, id, &next.title, next.parent)?;
            }
        }
        let mut undo = Self {
            space: self.space,
            ..Self::default()
        };
        let today = project::today();
        for mut w in self.writes {
            let id = w.id;
            let d = s
                .docs
                .iter_mut()
                .find(|d| d.id == id)
                .ok_or(Error::Missing)?;
            d.updated_at = today.clone();
            match &mut w.after {
                Data::Name(n) => {
                    d.title = n.title.clone();
                    d.parent_id = n.parent;
                    d.location = n.location.clone();
                }
                Data::Markdown(value) => {
                    let c = s
                        .doc_contents
                        .iter_mut()
                        .find(|d| d.doc_id == id)
                        .ok_or(Error::Missing)?;
                    c.markdown.clone_from(value);
                    c.revision = c.revision.saturating_add(1);
                }
                Data::Board(value) => {
                    let t = s
                        .boards
                        .iter_mut()
                        .find(|d| d.doc_id == id)
                        .ok_or(Error::Missing)?;
                    value.revision = t.revision.saturating_add(1);
                    t.clone_from(value);
                }
                Data::Slides(value) => {
                    let t = s
                        .slides
                        .iter_mut()
                        .find(|d| d.doc_id == id)
                        .ok_or(Error::Missing)?;
                    value.revision = t.revision.saturating_add(1);
                    t.clone_from(value);
                }
                Data::Base(value) => {
                    let t = s
                        .bases
                        .iter_mut()
                        .find(|d| d.doc_id == id)
                        .ok_or(Error::Missing)?;
                    value.revision = t.revision.saturating_add(1);
                    t.clone_from(value);
                }
            }
            undo.write(id, w.after, w.before, 1);
        }
        Ok(undo)
    }
}

fn validate_destination(
    s: &WorkspaceSnapshot,
    space: u64,
    id: u64,
    title: &str,
    parent: Option<u64>,
) -> Result<(), Error> {
    if title.trim().is_empty()
        || title.starts_with('.')
        || title.len() > 320
        || title.contains(['\r', '\n', '\0', '/', '\\', '|', '#', '[', ']'])
    {
        return Err(Error::Invalid);
    }
    if s.docs.iter().any(|d| {
        d.id != id
            && d.workspace_id == space
            && !d.trashed
            && d.parent_id == parent
            && super::stem(&d.title).to_lowercase() == super::stem(title).to_lowercase()
    }) {
        return Err(Error::Ambiguous);
    }
    if let Some(folder) = parent {
        if folder == id
            || !s.docs.iter().any(|d| {
                d.id == folder && d.kind == "folder" && !d.trashed && d.workspace_id == space
            })
            || project::path(s, folder).is_empty()
        {
            return Err(Error::Invalid);
        }
    }
    Ok(())
}

pub fn replace_note(
    s: &WorkspaceSnapshot,
    space: u64,
    id: u64,
    updated: String,
) -> Result<Plan, Error> {
    let old = s
        .doc_contents
        .iter()
        .find(|c| c.doc_id == id)
        .ok_or(Error::Missing)?;
    let mut plan = Plan {
        space,
        ..Plan::default()
    };
    plan.write(
        id,
        Data::Markdown(old.markdown.clone()),
        Data::Markdown(updated),
        1,
    );
    Ok(plan)
}

pub fn link_mention(s: &WorkspaceSnapshot, space: u64, m: &Mention) -> Result<Plan, Error> {
    let index = Index::new(s, space);
    let p = index.pages.get(&m.from).ok_or(Error::Missing)?;
    if p.text.get(m.range.clone()) != Some(m.original.as_str())
        || !p
            .doc
            .plain
            .iter()
            .any(|r| r.start <= m.range.start && m.range.end <= r.end)
    {
        return Err(Error::Stale);
    }
    let path = full_path(&index, m.to)?;
    if index.lookup(m.from, &path) != Ok(m.to) {
        return Err(Error::Ambiguous);
    }
    let mut body = p.text.to_string();
    body.replace_range(m.range.clone(), &format!("[[{path}|{}]]", m.original));
    replace_note(s, space, m.from, body)
}

pub fn full_path(index: &Index<'_>, id: u64) -> Result<String, Error> {
    let p = index.pages.get(&id).ok_or(Error::Missing)?;
    let mut path = p.path.clone();
    if !path.contains('/') && index.lookup(id, &path) != Ok(id) {
        path.insert(0, '/')
    }
    if index.lookup(id, &path) != Ok(id) {
        return Err(Error::Ambiguous);
    }
    Ok(path)
}

pub enum Rename<'a> {
    File { title: &'a str, parent: Option<u64> },
    Anchor { old: &'a str, new: &'a str },
}

pub fn rename(s: &WorkspaceSnapshot, space: u64, id: u64, op: Rename<'_>) -> Result<Plan, Error> {
    let index = Index::new(s, space);
    let subject = index.pages.get(&id).ok_or(Error::Missing)?;
    if subject.meta.kind != "doc" {
        return Err(Error::Invalid);
    }
    let mut plan = Plan {
        space,
        ..Plan::default()
    };
    let mut own = subject.text.to_string();
    let mut renamed_anchor = None;
    let target = match op {
        Rename::File { title, parent } => {
            let title = title.trim();
            validate_destination(s, space, id, title, parent)?;
            let mut dest = name(s, id)?;
            dest.title = title.to_owned();
            dest.parent = parent;
            dest.location = parent
                .and_then(|p| s.docs.iter().find(|d| d.id == p).map(|d| d.title.clone()))
                .or_else(|| {
                    s.workspaces
                        .iter()
                        .find(|w| w.id == space)
                        .map(|w| w.name.clone())
                })
                .unwrap_or_default();
            let path = if let Some(parent) = parent {
                format!("{}/{title}", project::path(s, parent))
            } else {
                format!("/{title}")
            };
            plan.summary = format!("{} → {path}", subject.path);
            plan.write(id, Data::Name(name(s, id)?), Data::Name(dest), 1);
            path
        }
        Rename::Anchor { old, new } => {
            if old.is_empty()
                || new.trim().is_empty()
                || new.contains(['#', '[', ']', '|', '\r', '\n'])
                || new.trim() != new
                || new.starts_with('^') != old.starts_with('^')
            {
                return Err(Error::Invalid);
            }
            if old.starts_with('^')
                && (new.len() < 2
                    || !new[1..]
                        .chars()
                        .all(|c| c.is_alphanumeric() || matches!(c, '-' | '_')))
            {
                return Err(Error::Invalid);
            }
            if index.hit(id, old).is_err()
                || !matches!(index.hit(id, new), Err(Issue::MissingAnchor))
            {
                return Err(Error::Ambiguous);
            }
            let a = subject
                .doc
                .anchors
                .iter()
                .find(|a| a.key == old)
                .ok_or(Error::Missing)?;
            plan.summary = format!("{old} → {new}");
            own.replace_range(a.name.clone(), new);
            renamed_anchor = Some((old, new));
            full_path(&index, id)?
        }
    };

    for (&from, page) in &index.pages {
        let mut count = 0;
        let mut blocked = false;
        let mut adjust = |text: &mut String| {
            let doc = links::parse(text);
            for link in doc.links.into_iter().rev() {
                let resolved = index.lookup(from, &link.target);
                if resolved == Err(Issue::Ambiguous) {
                    blocked = true;
                    continue;
                }
                let Ok(to) = resolved else { continue };
                let mut anchor = link.anchor.clone();
                let file = if let Some((old, new)) = renamed_anchor {
                    if to != id || !anchor.split('#').any(|part| part == old) {
                        continue;
                    }
                    if index.resolve(from, &link).is_err() {
                        blocked = true;
                        continue;
                    }
                    anchor = anchor
                        .split('#')
                        .map(|p| if p == old { new } else { p })
                        .collect::<Vec<_>>()
                        .join("#");
                    link.target.clone()
                } else if to == id && !link.target.is_empty() {
                    target.clone()
                } else if from == id
                    && (link.target.starts_with("./") || link.target.starts_with("../"))
                {
                    let Ok(path) = full_path(&index, to) else {
                        blocked = true;
                        continue;
                    };
                    path
                } else {
                    continue;
                };
                let mut replacement = if link.embed {
                    "![[".to_owned()
                } else {
                    "[[".to_owned()
                };
                if link.range.start < doc.properties.body
                    && (file.contains(['\'', '"']) || anchor.contains(['\'', '"']))
                {
                    blocked = true;
                    continue;
                }
                replacement.push_str(&file);
                if link.target.to_lowercase().ends_with(".md")
                    && !file.to_lowercase().ends_with(".md")
                {
                    replacement.push_str(".md");
                }
                if !anchor.is_empty() {
                    replacement.push('#');
                    replacement.push_str(&anchor);
                }
                if !link.label.is_empty() {
                    replacement.push('|');
                    replacement.push_str(&link.label);
                }
                replacement.push_str("]]");
                if text[link.range.clone()] != replacement {
                    text.replace_range(link.range, &replacement);
                    count += 1;
                }
            }
        };
        match page.meta.kind.as_str() {
            "doc" => {
                let mut changed = if from == id {
                    own.clone()
                } else {
                    page.text.to_string()
                };
                adjust(&mut changed);
                plan.write(
                    from,
                    Data::Markdown(page.text.to_string()),
                    Data::Markdown(changed),
                    count.max(1),
                );
            }
            "slides" => {
                if let Some(old) = s.slides.iter().find(|d| d.doc_id == from) {
                    let mut changed = old.clone();
                    for slide in &mut changed.pages {
                        adjust(&mut slide.title);
                        adjust(&mut slide.subtitle);
                        adjust(&mut slide.notes);
                        for bullet in &mut slide.bullets {
                            adjust(bullet);
                        }
                        for e in &mut slide.elements {
                            adjust(&mut e.body);
                            adjust(&mut e.title);
                        }
                    }
                    if count > 0 {
                        plan.write(
                            from,
                            Data::Slides(old.clone()),
                            Data::Slides(changed),
                            count,
                        )
                    }
                }
            }
            "board" | "whiteboard" => {
                if let Some(old) = s.boards.iter().find(|d| d.doc_id == from) {
                    let mut changed = old.clone();
                    for node in &mut changed.nodes {
                        adjust(&mut node.label);
                    }
                    if count > 0 {
                        plan.write(from, Data::Board(old.clone()), Data::Board(changed), count)
                    }
                }
            }
            "base" => {
                if let Some(old) = s.bases.iter().find(|d| d.doc_id == from) {
                    let mut changed = old.clone();
                    for row in &mut changed.records {
                        adjust(&mut row.title);
                    }
                    if count > 0 {
                        plan.write(from, Data::Base(old.clone()), Data::Base(changed), count)
                    }
                }
            }
            _ => {}
        }
        if blocked {
            plan.uncertain.push(from);
        }
    }
    Ok(plan)
}
