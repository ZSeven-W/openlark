//! Local source history, independent of the cloud snapshot. Only the explicitly
//! reviewed chain is ever converted to hub evidence. Authorize files *before*
//! resolving imports; filtering an already linked graph leaks private neighbors.
use super::{digest, Evidence};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

mod analysis;
mod coverage;
mod graph;
mod recall;
pub use graph::{Edge, Graph, Impact, Kind, Node, Relation};
pub use recall::{query_graph, query_terms};
#[cfg(test)]
mod tests;

pub const MAX_FILES: usize = 1024;
pub const MAX_FILE: usize = 512 * 1024;
pub const MAX_TOTAL: usize = 8 * 1024 * 1024;
const MAX_REVISIONS: usize = 6;

pub fn language(path: &str) -> Option<&'static str> {
    Some(
        match path.rsplit('.').next()?.to_ascii_lowercase().as_str() {
            "rs" => "Rust",
            "ts" | "mts" | "cts" => "TypeScript",
            "tsx" => "TSX",
            "js" | "mjs" | "cjs" => "JavaScript",
            "jsx" => "JSX",
            "ets" => "ArkTS",
            "py" => "Python",
            "go" => "Go",
            "java" => "Java",
            "kt" | "kts" => "Kotlin",
            "swift" => "Swift",
            "c" | "h" => "C",
            "cc" | "cpp" | "hpp" => "C++",
            "sql" => "SQL",
            "sh" => "Shell",
            "md" | "mdx" => "Markdown",
            _ => return None,
        },
    )
}

pub fn safe_segment(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 255
        && !name.starts_with('.')
        && !name.ends_with(['.', ' '])
        && !name.contains(['\\', '/', ':'])
        && !name.chars().any(char::is_control)
        && !matches!(
            name.to_ascii_lowercase().as_str(),
            "node_modules"
                | "target"
                | "build"
                | "dist"
                | "out"
                | "vendor"
                | "coverage"
                | "__pycache__"
                | "__macosx"
                | "secrets"
                | "credentials"
                | "generated"
                | "fixtures-private"
        )
}

pub fn allowed(path: &str) -> bool {
    path.len() <= 768
        && path.contains('.')
        && path.split('/').all(safe_segment)
        && language(path).is_some()
        && !path.to_ascii_lowercase().ends_with(".min.js")
}

#[derive(Clone, Serialize, Deserialize, Debug)]
pub struct Source {
    pub path: String,
    pub body: String,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Batch {
    /// Locally generated repository key, never a full filesystem path.
    pub repo: String,
    pub branch: String,
    pub commit: String,
    pub working: bool,
    pub files: Vec<Source>,
    #[serde(default)]
    pub skipped: usize,
}

#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Revision {
    pub repo: String,
    pub branch: String,
    pub commit: String,
    pub working: bool,
    pub content: String,
}

struct Unit {
    hash: String,
    lines: Vec<usize>,
    text: String,
    facts: analysis::Facts,
}
impl Unit {
    fn line(&self, number: usize) -> Option<&str> {
        let start = *self.lines.get(number.checked_sub(1)?)?;
        let end = self.lines.get(number).copied().unwrap_or(self.text.len());
        self.text.get(start..end).map(str::trim_end)
    }
}

pub struct Snapshot {
    pub revision: Revision,
    files: BTreeMap<String, Arc<Unit>>,
    pub parsed: usize,
    pub skipped: usize,
}
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Change {
    Added(String),
    Modified(String),
    Removed(String),
    Renamed {
        from: String,
        to: String,
        exact: bool,
    },
}

impl Snapshot {
    pub fn count(&self) -> usize {
        self.files.len()
    }

    pub fn graph(&self, can_read: impl Fn(&str) -> bool) -> Graph {
        Graph::from_snapshot(self, can_read)
    }

    pub fn compared_graph(&self, base: Option<&Self>, can_read: impl Fn(&str) -> bool) -> Graph {
        let mut g = self.graph(can_read);
        if let Some(old) = base {
            g.link_delta(self, old);
        }
        g
    }

    pub fn line(&self, path: &str, line: usize) -> Option<&str> {
        self.files.get(path)?.line(line)
    }

    /// First differing source line. Include a trailing deletion even if the
    /// target file no longer has a line there.
    pub fn first_change(&self, old: &Self, path: &str) -> Option<usize> {
        if self.revision.repo != old.revision.repo
            || self.revision.branch != old.revision.branch
            || (old.revision.working && !self.revision.working)
        {
            return None;
        }
        let (a, b) = (old.files.get(path)?, self.files.get(path)?);
        if a.hash == b.hash {
            return None;
        }
        Some(
            (1..=a.lines.len().max(b.lines.len()))
                .find(|&line| a.line(line) != b.line(line))
                .unwrap_or(1),
        )
    }

    pub fn diff(&self, old: &Self, can_read: impl Fn(&str) -> bool) -> Vec<Change> {
        if self.revision.repo != old.revision.repo
            || self.revision.branch != old.revision.branch
            || (old.revision.working && !self.revision.working)
        {
            return Vec::new();
        }
        let mut removed: BTreeSet<_> = old
            .files
            .keys()
            .filter(|name| can_read(name) && !self.files.contains_key(*name))
            .cloned()
            .collect();
        let mut changes = Vec::new();
        for (name, unit) in self.files.iter().filter(|(p, _)| can_read(p)) {
            if let Some(previous) = old.files.get(name) {
                if previous.hash != unit.hash {
                    changes.push(Change::Modified(name.clone()));
                }
                continue;
            }
            let matching: Vec<_> = removed
                .iter()
                .filter(|k| old.files[*k].hash == unit.hash)
                .collect();
            let (rename, exact) = match matching.as_slice() {
                [one] => (Some((*one).clone()), true),
                [] if !unit.facts.api.is_empty() => {
                    // A stable public symbol set is a useful candidate, never
                    // claim proof if the contents also changed.
                    let candidates: Vec<_> = removed
                        .iter()
                        .filter(|k| {
                            language(k) == language(name)
                                && old.files[*k].facts.api == unit.facts.api
                        })
                        .collect();
                    match candidates.as_slice() {
                        [one] => (Some((*one).clone()), false),
                        _ => (None, false),
                    }
                }
                _ => (None, false),
            };
            if let Some(from) = rename {
                removed.remove(&from);
                changes.push(Change::Renamed {
                    from,
                    to: name.clone(),
                    exact,
                });
            } else {
                changes.push(Change::Added(name.clone()));
            }
        }
        changes.extend(removed.into_iter().map(Change::Removed));
        changes
    }
}

#[derive(Default)]
pub struct History {
    entries: Vec<Snapshot>,
}
impl History {
    pub fn get(&self, i: usize) -> Option<&Snapshot> {
        self.entries.get(i)
    }
    pub fn revisions(&self) -> impl Iterator<Item = (usize, &Revision)> {
        self.entries
            .iter()
            .enumerate()
            .map(|(i, s)| (i, &s.revision))
    }
    pub fn previous(&self, i: usize) -> Option<usize> {
        let rev = &self.get(i)?.revision;
        self.revisions().find_map(|(idx, r)| {
            (idx > i && rev.repo == r.repo && rev.branch == r.branch && (rev.working || !r.working))
                .then_some(idx)
        })
    }

    /// Inputs are complete trees. Reuse lexical facts by content and language,
    /// then re-resolve relations so moved or deleted targets never survive.
    pub fn index(&mut self, mut batch: Batch) -> Result<(), String> {
        if batch.files.is_empty() {
            return Err("No supported source files".into());
        }
        if batch.files.len() > MAX_FILES
            || ![&batch.repo, &batch.branch, &batch.commit]
                .iter()
                .all(|s| !s.trim().is_empty() && s.len() <= 180 && !s.chars().any(char::is_control))
        {
            return Err("Check repository, revision or file count".into());
        }
        batch.files.sort_by(|a, b| a.path.cmp(&b.path));
        let mut cache = BTreeMap::new();
        for entry in &self.entries {
            if entry.revision.repo != batch.repo || entry.revision.branch != batch.branch {
                continue;
            }
            for (path, unit) in &entry.files {
                cache.insert((language(path), unit.hash.clone()), unit.clone());
            }
        }
        let mut hashes = String::new();
        let mut files = BTreeMap::new();
        let mut total = 0;
        let mut parsed = 0;
        let mut nodes = 0;
        for file in batch.files {
            total += file.body.len();
            if total > MAX_TOTAL
                || file.body.len() > MAX_FILE
                || !allowed(&file.path)
                || files.contains_key(&file.path)
                || file.body.contains('\0')
            {
                return Err("Invalid source or tree size limit exceeded".into());
            }
            let hash = digest(&file.body);
            hashes.push_str(&format!("{}:{}{};", file.path.len(), file.path, hash));
            let lang = language(&file.path);
            let key = (lang, hash.clone());
            let unit = if let Some(old) = cache.get(&key) {
                old.clone()
            } else {
                let mut lines = vec![0];
                lines.extend(file.body.match_indices('\n').map(|(i, _)| i + 1));
                let facts = analysis::parse(lang.ok_or("Unknown language")?, &file.body, &lines)?;
                parsed += 1;
                let value = Arc::new(Unit {
                    hash,
                    lines,
                    text: file.body,
                    facts,
                });
                cache.insert(key, value.clone());
                value
            };
            nodes += unit.facts.size();
            if nodes > 100_000 {
                return Err("Too many symbols. Choose a smaller folder.".into());
            }
            files.insert(file.path, unit);
        }
        let revision = Revision {
            repo: batch.repo,
            branch: batch.branch,
            commit: batch.commit,
            working: batch.working,
            content: digest(&hashes),
        };
        self.entries.retain(|old| old.revision != revision);
        self.entries.insert(
            0,
            Snapshot {
                revision,
                files,
                parsed,
                skipped: batch.skipped,
            },
        );
        self.entries.truncate(MAX_REVISIONS);
        Ok(())
    }
}
