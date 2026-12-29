//! Notebook records refer to live documents. Files and fixed revisions are added
//! only by explicit selection. Query results are ephemeral and verified on use.
use super::{digest, load, now, save, Evidence};
use crate::{project, WorkspaceSnapshot};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

mod conflicts;
mod gaps;
mod ingest;
pub use gaps::{assign, assign_gap, Gap};
mod query;
mod sources;
pub use ingest::{add_files, recognize, source_data, Batch, ImportTask, MAX_IMPORT};
pub use query::{ask, current_refs, latest, recall, verify, Answer, Conflict};
pub use sources::{catalog, inspect, paragraph, Row, Status};
#[cfg(test)]
mod tests;

const AREA: &str = "notebooks";
pub const MAX_SOURCES: usize = 512;
const MAX_INDEX: usize = 2 * 1024 * 1024;
const MAX_ROWS: usize = 16000;
pub type Outcome<T> = Result<T, String>;

#[derive(Default, Clone, Debug, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Library {
    pub books: Vec<Book>,
    pub saved: Vec<Note>,
    pub gaps: Vec<Gap>,
    serial: u64,
}

#[derive(Default, Clone, Debug, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Book {
    pub id: String,
    pub name: String,
    pub scope: String,
    pub sources: Vec<Source>,
    pub excluded: BTreeSet<String>,
}

#[derive(Default, Clone, Debug, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Source {
    pub id: String,
    pub doc_id: u64,
    pub title: String,
    pub included: bool,
    pub revisions: Vec<Edition>,
    pub pinned: Option<String>,
    pub synced: i64,
    pub checked_revision: String,
}

#[derive(Default, Clone, Debug, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Edition {
    pub revision: String,
    pub kind: String,
    pub date: String,
    pub owner: String,
    pub path: String,
    pub rows: Vec<Row>,
    pub error: String,
    pub file: String,
}

#[derive(Default, Clone, Debug, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Note {
    pub doc_id: u64,
    pub notebook: String,
    pub question: String,
    pub refs: Vec<Evidence>,
    pub generated: String,
}

fn work(s: &WorkspaceSnapshot, w: u64) -> bool {
    s.workspaces.iter().any(|x| x.id == w)
}

pub fn scope(s: &WorkspaceSnapshot, w: u64, id: &str) -> Option<String> {
    if !work(s, w) {
        return None;
    }
    if id.is_empty() {
        return Some("private".into());
    }
    let lib = Library::read(s, w);
    Some(lib.get(id).ok()?.scope.clone())
}

pub fn list(s: &WorkspaceSnapshot, w: u64) -> Vec<(String, String)> {
    Library::read(s, w)
        .books
        .into_iter()
        .filter(|b| b.valid())
        .map(|b| (b.id, b.name))
        .collect()
}

impl Library {
    pub fn read(s: &WorkspaceSnapshot, w: u64) -> Self {
        if !work(s, w) {
            return Self::default();
        }
        load(s, w, AREA)
    }

    pub fn write(&self, s: &mut WorkspaceSnapshot, w: u64) -> Outcome<()> {
        if !work(s, w) {
            return Err("Workspace unavailable".into());
        }
        save(s, w, AREA, self)?;
        // Drop orphan originals only when the last notebook has detached them.
        if let Some(blobs) = s
            .projects
            .get_mut(&format!("hub:{w}:notebookfiles"))
            .and_then(|v| v.as_object_mut())
        {
            let linked = self
                .books
                .iter()
                .flat_map(|b| &b.sources)
                .flat_map(|src| &src.revisions)
                .map(|e| e.file.as_str())
                .collect::<BTreeSet<_>>();
            blobs.retain(|id, _| linked.contains(id.as_str()));
        }
        Ok(())
    }

    pub fn get(&self, id: &str) -> Outcome<&Book> {
        self.books
            .iter()
            .find(|b| b.id == id && b.valid())
            .ok_or_else(|| "Notebook unavailable".into())
    }
    pub fn get_mut(&mut self, id: &str) -> Outcome<&mut Book> {
        self.books
            .iter_mut()
            .find(|b| b.id == id && b.valid())
            .ok_or_else(|| "Notebook unavailable".into())
    }

    pub fn create(&mut self, name: &str, scope: &str) -> Outcome<String> {
        let name = name.trim();
        if self.books.len() >= 100
            || name.is_empty()
            || name.chars().count() > 96
            || name.chars().any(char::is_control)
            || self.books.iter().any(|b| b.name.eq_ignore_ascii_case(name))
        {
            return Err("Use a unique notebook name (1–96 characters)".into());
        }
        if !matches!(scope, "private" | "team" | "external") {
            return Err("Unknown audience".into());
        }
        self.serial = self.serial.checked_add(1).ok_or("Too many notebooks")?;
        let id = format!(
            "nb-{}-{}",
            self.serial,
            &digest(&format!("{}|{name}|{}", now(), self.serial))[..12]
        );
        self.books.push(Book {
            id: id.clone(),
            name: name.into(),
            scope: scope.into(),
            ..Default::default()
        });
        Ok(id)
    }
}

impl Book {
    fn valid(&self) -> bool {
        !self.id.is_empty() && matches!(self.scope.as_str(), "private" | "team" | "external")
    }
    pub fn excludes(&self, path: &str) -> bool {
        self.excluded.iter().any(|p| {
            path == p
                || path
                    .strip_prefix(p.as_str())
                    .is_some_and(|tail| tail.starts_with('/'))
        })
    }
    pub fn toggle_folder(&mut self, path: &str) -> Outcome<()> {
        let path = path.trim().trim_matches('/');
        if path.is_empty()
            || path.len() > 512
            || path.split('/').any(|p| matches!(p, "" | "." | ".."))
        {
            return Err("Enter a relative folder name".into());
        }
        if !self.excluded.remove(path) {
            self.excluded.insert(path.into());
        }
        Ok(())
    }

    pub fn attach(&mut self, s: &WorkspaceSnapshot, w: u64, id: u64) -> Outcome<()> {
        if self.sources.len() >= MAX_SOURCES || self.sources.iter().any(|x| x.doc_id == id) {
            return Err("Already added or notebook full".into());
        }
        if !work(s, w) || id == 0 {
            return Err("Source unavailable".into());
        }
        let doc = s
            .docs
            .iter()
            .find(|d| d.workspace_id == w && d.id == id && !d.trashed && d.kind != "folder")
            .ok_or("Source unavailable")?;
        if project::path(s, id).is_empty() {
            return Err("Source unavailable".into());
        }
        self.sources.push(Source {
            id: format!("doc-{id}"),
            doc_id: id,
            title: doc.title.clone(),
            checked_revision: sources::live(s, w, id)
                .map(|e| e.revision)
                .unwrap_or_default(),
            included: true,
            synced: now(),
            ..Default::default()
        });
        Ok(())
    }
    pub fn source(&mut self, id: &str) -> Outcome<&mut Source> {
        self.sources
            .iter_mut()
            .find(|src| src.id == id)
            .ok_or_else(|| "Source unavailable".into())
    }
    pub fn pin(
        &mut self,
        s: &WorkspaceSnapshot,
        w: u64,
        id: &str,
        revision: Option<&str>,
    ) -> Outcome<()> {
        let src = self.source(id)?;
        let Some(revision) = revision else {
            src.pinned = None;
            return Ok(());
        };
        if src.doc_id != 0 {
            let entry = sources::live(s, w, src.doc_id).ok_or("Source unavailable")?;
            if !entry.error.is_empty() {
                return Err(entry.error);
            }
            if entry.revision == revision && !src.revisions.iter().any(|v| v.revision == revision) {
                if src.revisions.len() >= 20 {
                    return Err("Version history full".into());
                }
                src.revisions.push(entry);
            }
        }
        if !src.revisions.iter().any(|v| v.revision == revision) {
            return Err("Version unavailable".into());
        }
        src.pinned = Some(revision.to_owned());
        Ok(())
    }
}

fn create_doc(s: &mut WorkspaceSnapshot, w: u64, title: &str, body: &str) -> Outcome<u64> {
    let ws = s
        .workspaces
        .iter()
        .find(|x| x.id == w)
        .ok_or("Workspace unavailable")?
        .name
        .clone();
    let id = project::add_note(s, None, title, body);
    let doc = s.docs.last_mut().ok_or("Cannot save note")?;
    doc.workspace_id = w;
    doc.location = ws;
    Ok(id)
}

pub fn save_note(
    s: &mut WorkspaceSnapshot,
    w: u64,
    id: &str,
    answer: &Answer,
    existing: Option<u64>,
) -> Outcome<u64> {
    if answer.hits.is_empty() || answer.hits.iter().any(|h| !verify(s, w, id, h)) {
        return Err("Sources changed. Search again before saving.".into());
    }
    let mut lib = Library::read(s, w);
    let generated = answer.markdown();
    let title = format!(
        "研究 · {}",
        answer.question.chars().take(48).collect::<String>()
    );
    let doc_id = if let Some(existing) = existing {
        let old = lib
            .saved
            .iter()
            .find(|x| x.doc_id == existing && x.notebook == id && x.question == answer.question)
            .ok_or("Saved note unavailable")?;
        if !s
            .docs
            .iter()
            .any(|m| m.id == existing && m.workspace_id == w && !m.trashed)
        {
            return Err("Note was removed".into());
        }
        let body = s
            .doc_contents
            .iter_mut()
            .find(|d| d.doc_id == existing)
            .ok_or("Note unavailable")?;
        if old.generated.is_empty() || !body.markdown.contains(&old.generated) {
            return Err("Edited note. Save a separate copy to preserve your changes.".into());
        }
        body.markdown = body.markdown.replacen(&old.generated, &generated, 1);
        body.revision = body.revision.saturating_add(1);
        if let Some(m) = s.docs.iter_mut().find(|m| m.id == existing) {
            m.updated_at = project::today()
        }
        existing
    } else {
        create_doc(s, w, &title, &generated)?
    };
    lib.saved.retain(|n| n.doc_id != doc_id);
    lib.saved.push(Note {
        doc_id,
        notebook: id.into(),
        question: answer.question.clone(),
        refs: answer.hits.clone(),
        generated,
    });
    lib.write(s, w)?;
    Ok(doc_id)
}
