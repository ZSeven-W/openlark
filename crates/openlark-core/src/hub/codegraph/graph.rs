//! Every relation carries its own witness. No edge is generated for an
//! unresolved explicit import or an ambiguous target. Traversal is O(V + E).
use super::{analysis::Link, digest, Evidence, Snapshot};
use crate::code_analysis::{is_test_path, Import};
use crate::llm_wiki::{
    CodeKnowledgeGraph, KgNodeKind, KgRelation, KnowledgeGraphEdge, KnowledgeGraphNode,
};
use std::collections::{BTreeMap, BTreeSet, VecDeque};

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum Kind {
    File,
    Function,
    Type,
    Implementation,
    Test,
    Table,
    Column,
    Surface,
    Route,
    Symbol,
    Requirement,
    Decision,
    PullRequest,
    Commit,
    Release,
    Feedback,
    Rollback,
    Note,
}
impl Kind {
    fn kg(self) -> KgNodeKind {
        match self {
            Self::File => KgNodeKind::File,
            Self::Route => KgNodeKind::Route,
            Self::Table => KgNodeKind::Table,
            Self::Requirement
            | Self::Decision
            | Self::PullRequest
            | Self::Commit
            | Self::Release
            | Self::Feedback
            | Self::Rollback
            | Self::Note => KgNodeKind::WikiPage,
            _ => KgNodeKind::Symbol,
        }
    }
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Relation {
    Defines,
    Calls,
    Implements,
    UsesTable,
    Tests,
    Mentions,
    Dispatches,
    Imports,
    Changed,
}
impl Relation {
    fn kg(self) -> KgRelation {
        match self {
            Self::Defines => KgRelation::Contains,
            Self::Calls | Self::Tests => KgRelation::References,
            Self::Implements => KgRelation::Implements,
            Self::Dispatches => KgRelation::ExposesRoute,
            Self::UsesTable => KgRelation::PersistsTable,
            Self::Imports | Self::Changed => KgRelation::DependsOn,
            Self::Mentions => KgRelation::DocumentedBy,
        }
    }
}
#[derive(Clone, Debug)]
pub struct Node {
    pub id: usize,
    pub label: String,
    pub path: String,
    pub line: usize,
    pub kind: Kind,
    pub boundary: String,
}
#[derive(Clone, Debug)]
pub struct Edge {
    pub from: usize,
    pub to: usize,
    pub relation: Relation,
    pub path: String,
    pub line: usize,
    pub inferred: bool,
}
impl Edge {
    pub fn other(&self, node: usize) -> usize {
        if self.from == node {
            self.to
        } else {
            self.from
        }
    }
}
#[derive(Clone, Debug)]
pub struct Impact {
    pub id: usize,
    pub distance: usize,
    pub inferred: bool,
    pub test_link: bool,
}
#[derive(Default)]
pub struct Graph {
    pub nodes: Vec<Node>,
    pub edges: Vec<Edge>,
    adjacent: Vec<Vec<usize>>,
    revision: String,
    scope: String,
    binding: String,
    manual: Vec<Event>,
    pub(super) coverage: super::coverage::Coverage,
}
#[derive(serde::Serialize, serde::Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
struct Event {
    target: usize,
    anchor: String,
    kind: Kind,
    label: String,
}
#[derive(serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct EventFile {
    format: String,
    binding: String,
    events: Vec<Event>,
}
type Symbols = BTreeMap<String, Vec<usize>>;
fn system(path: &str) -> String {
    let mut parts = path.split('/');
    match (parts.next(), parts.next(), parts.next()) {
        (
            Some(p @ ("crates" | "packages" | "apps" | "services" | "libs" | "src")),
            Some(q),
            Some(_),
        ) => format!("{p}/{q}"),
        (Some(dir), Some(_), _) => dir.to_owned(),
        _ => "/".into(),
    }
}

fn module_path(origin: &str, import: &str) -> Option<String> {
    let folder = origin.rsplit_once('/').map_or("", |(d, _)| d);
    let rust = origin.ends_with(".rs");
    let mut parts: Vec<_> = folder.split('/').filter(|x| !x.is_empty()).collect();
    if rust {
        let mut items = import.split("::").peekable();
        match items.peek().copied()? {
            "crate" => {
                items.next();
                let n = parts.iter().rposition(|k| *k == "src").map_or(0, |i| i + 1);
                parts.truncate(n);
            }
            "super" | "self" => {
                let filename = origin.rsplit('/').next()?.strip_suffix(".rs")?;
                if !matches!(filename, "lib" | "main" | "mod") {
                    parts.push(filename)
                }
            }
            _ => {}
        }
        for item in items {
            match item {
                "super" => {
                    parts.pop()?;
                }
                "self" => {}
                "" => return None,
                other => parts.push(other),
            }
        }
    } else {
        if !import.starts_with('.') {
            return None;
        }
        for piece in import.split('/') {
            match piece {
                "" | "." => {}
                ".." => {
                    parts.pop()?;
                }
                path => parts.push(path),
            }
        }
    }
    Some(parts.join("/"))
}
fn resolve_file(origin: &str, import: &str, files: &BTreeMap<&str, usize>) -> Option<usize> {
    let key = module_path(origin, import)?;
    if let Some(id) = files.get(key.as_str()) {
        return Some(*id);
    }
    let base = key.strip_suffix(".js").unwrap_or(&key);
    let suffixes: &[&str] = if origin.ends_with(".rs") {
        &[".rs", "/mod.rs"]
    } else {
        &[
            ".ts",
            ".tsx",
            ".js",
            ".jsx",
            "/index.ts",
            "/index.tsx",
            "/index.js",
        ]
    };
    suffixes
        .iter()
        .find_map(|ext| files.get(format!("{base}{ext}").as_str()).copied())
}

struct Resolver<'a> {
    nodes: &'a [Node],
    names: &'a Symbols,
    files: &'a BTreeMap<&'a str, usize>,
}
impl Resolver<'_> {
    fn target(&self, source: &str, imports: &[Import], r: &Link) -> Option<(usize, bool)> {
        let (head, tail) = r.to.split_once("::").unwrap_or((&r.to, ""));
        let import = imports.iter().find(|i| i.local == head && i.local != "*");
        let mut guessed = r.inferred;
        let mut required = None;
        let mut name = r.to.clone();
        if let Some(i) = import {
            required = Some(resolve_file(source, &i.source, self.files)?);
            if i.name == "*" && !tail.is_empty() {
                name = tail.into();
                guessed = false;
            } else if i.name != "default" && i.name != "*" {
                name = if tail.is_empty() {
                    i.name.clone()
                } else {
                    format!("{}::{tail}", i.name)
                };
            }
        } else if let Some((module, symbol)) = r.to.rsplit_once("::") {
            if let Some(file) = resolve_file(source, module, self.files) {
                name = symbol.to_owned();
                required = Some(file);
            } else if !self.names.contains_key(&r.to) {
                name = symbol.to_owned();
                guessed = true;
            }
        }
        let options = self.names.get(&name)?;
        let mut matches = options.iter().copied().filter(|&k| {
            let n = &self.nodes[k];
            if let Some(file) = required {
                if self.nodes[file].path != n.path {
                    return false;
                }
            }
            match r.relation {
                Relation::UsesTable => n.kind == Kind::Table,
                Relation::Implements => n.kind == Kind::Type || n.kind == Kind::Symbol,
                Relation::Calls | Relation::Tests | Relation::Dispatches => matches!(
                    n.kind,
                    Kind::Function | Kind::Symbol | Kind::Test | Kind::Type
                ),
                _ => true,
            }
        });
        let mut same = matches.clone().filter(|&i| self.nodes[i].path == source);
        if let Some(only) = same.next() {
            return same.next().is_none().then_some((only, guessed));
        }
        let only = matches.next()?;
        if matches.next().is_some() {
            return None;
        }
        guessed |= required.is_none() && r.relation != Relation::Mentions;
        Some((only, guessed))
    }
}
impl Graph {
    fn node(&mut self, label: &str, kind: Kind, path: &str, line: usize) -> usize {
        let id = self.nodes.len();
        self.nodes.push(Node {
            id,
            label: label.into(),
            kind,
            path: path.into(),
            line,
            boundary: system(path),
        });
        self.adjacent.push(vec![]);
        id
    }
    fn edge(&mut self, from: usize, to: usize, relation: Relation, line: usize, inferred: bool) {
        if from == to {
            return;
        }
        let id = self.edges.len();
        self.edges.push(Edge {
            from,
            to,
            relation,
            path: self.nodes[from].path.clone(),
            line,
            inferred,
        });
        self.adjacent[from].push(id);
        self.adjacent[to].push(id);
    }
    pub(super) fn from_snapshot(snapshot: &Snapshot, can_read: impl Fn(&str) -> bool) -> Self {
        let mut g = Self::default();
        let mut names = Symbols::new();
        let mut files = BTreeMap::new();
        let mut scope = String::new();
        for (path, unit) in snapshot.files.iter().filter(|(path, _)| can_read(path)) {
            let file = g.node(path, Kind::File, path, 1);
            files.insert(path.as_str(), file);
            names.entry(path.clone()).or_default().push(file);
            scope.push_str(&format!("{}:{}{};", path.len(), path, unit.hash));
            for item in &unit.facts.items {
                let kind = if item.kind == Kind::Function && is_test_path(path) {
                    Kind::Test
                } else {
                    item.kind
                };
                let id = g.node(&item.label, kind, path, item.line);
                g.edge(file, id, Relation::Defines, item.line, false);
                if kind != Kind::Implementation {
                    names.entry(item.label.clone()).or_default().push(id);
                    if let Some((_, leaf)) = item.label.rsplit_once("::") {
                        names.entry(leaf.into()).or_default().push(id);
                    }
                }
            }
        }
        let rev = &snapshot.revision;
        g.coverage.bind(snapshot, files.keys().copied());
        g.revision = format!(
            "{}@{}{} / {}",
            rev.branch,
            rev.commit,
            if rev.working { " + working tree" } else { "" },
            &digest(&scope)[..12]
        );
        g.scope = digest(&format!("{}:{}", rev.repo, g.revision));
        g.binding = digest(
            &serde_json::json!([
                rev.repo,
                rev.branch,
                rev.commit,
                rev.working,
                rev.content,
                digest(&scope)
            ])
            .to_string(),
        );
        for (&path, &fid) in &files {
            let facts = &snapshot.files[path].facts;
            let mut imported = BTreeSet::new();
            for import in &facts.imports {
                if let Some(other) = resolve_file(path, &import.source, &files) {
                    if imported.insert(other) {
                        g.edge(fid, other, Relation::Imports, import.line, false);
                    }
                }
            }
            for link in &facts.links {
                let from = fid + 1 + link.from;
                let resolver = Resolver {
                    nodes: &g.nodes,
                    names: &names,
                    files: &files,
                };
                let target = link
                    .target
                    .map(|k| (fid + 1 + k, false))
                    .or_else(|| resolver.target(path, &facts.imports, link));
                if let Some((to, guess)) = target {
                    let kind =
                        if link.relation == Relation::Calls && g.nodes[from].kind == Kind::Test {
                            Relation::Tests
                        } else {
                            link.relation
                        };
                    g.edge(from, to, kind, link.line, guess);
                }
            }
        }
        g
    }
    /// Link each visible changed file to its own scoped revision, with
    /// a witness at the first differing line. Removed paths have no current
    /// source to cite and remain in the filtered revision comparison only.
    pub(super) fn link_delta(&mut self, current: &Snapshot, base: &Snapshot) {
        let rev = &current.revision;
        if rev.repo != base.revision.repo
            || rev.branch != base.revision.branch
            || (base.revision.working && !rev.working)
        {
            return;
        }
        let mut revision = None;
        let label = format!(
            "{} → {}{}",
            base.revision.commit,
            rev.commit,
            if rev.working { " *" } else { "" }
        );
        for file in 0..self.nodes.len() {
            let node = &self.nodes[file];
            if node.kind != Kind::File {
                continue;
            }
            let path = node.path.clone();
            let new = &current.files[&path];
            let old = base.files.get(&path);
            if old.is_some_and(|old| old.hash == new.hash) {
                continue;
            }
            let first = current
                .first_change(base, &path)
                .unwrap_or(1)
                .min(new.lines.len());
            let id = *revision.get_or_insert_with(|| self.node(&label, Kind::Commit, &path, first));
            self.edge(file, id, Relation::Changed, first, false);
        }
    }
    pub fn binding(&self) -> &str {
        &self.binding
    }
    pub fn revision(&self) -> &str {
        &self.revision
    }
    pub fn adjacent(&self, node: usize) -> impl Iterator<Item = usize> + '_ {
        self.adjacent.get(node).into_iter().flatten().copied()
    }
    pub fn crosses_boundary(&self, edge: &Edge) -> bool {
        edge.relation != Relation::Changed
            && self.nodes[edge.from].boundary != self.nodes[edge.to].boundary
    }

    fn anchor(&self, target: usize, events: &[Event]) -> Option<String> {
        let count = self.nodes.len() - self.manual.len();
        if target < count {
            let node = &self.nodes[target];
            return Some(digest(
                &serde_json::json!([node.id, node.path, node.kind, node.line, node.label])
                    .to_string(),
            ));
        }
        Some(digest(
            &serde_json::to_string(events.get(target - count)?).ok()?,
        ))
    }
    fn valid_event(kind: Kind, label: &str) -> bool {
        matches!(
            kind,
            Kind::Requirement
                | Kind::Decision
                | Kind::PullRequest
                | Kind::Commit
                | Kind::Test
                | Kind::Release
                | Kind::Feedback
                | Kind::Rollback
        ) && !label.is_empty()
            && label.trim() == label
            && label.len() <= 240
            && !label.chars().any(char::is_control)
    }
    /// Only user-provided labels and opaque target fingerprints leave this graph.
    /// The host writes the result to a user-selected local file, never a snapshot.
    pub fn export_events(&self) -> Option<String> {
        if self.manual.is_empty() {
            return None;
        }
        serde_json::to_string(&serde_json::json!({
            "format":"openlark-events-v1", "binding":self.binding, "events":self.manual
        }))
        .ok()
    }
    /// Validate all targets, including chains, before mutating the graph.
    /// Imported records are always unverified, even after an exact match.
    pub fn import_events(&mut self, bytes: &str) -> Option<usize> {
        if bytes.len() > 512 * 1024 || self.binding.is_empty() {
            return None;
        }
        let file: EventFile = serde_json::from_str(bytes).ok()?;
        if file.format != "openlark-events-v1"
            || file.binding != self.binding
            || file.events.is_empty()
            || file.events.len() > 512
            || !file.events.starts_with(&self.manual)
        {
            return None;
        }
        for (i, item) in file.events.iter().enumerate() {
            if !Self::valid_event(item.kind, &item.label)
                || self.anchor(item.target, &file.events[..i])? != item.anchor
            {
                return None;
            }
        }
        let added = file.events.len() - self.manual.len();
        for item in file.events.into_iter().skip(self.manual.len()) {
            self.annotate(item.target, item.kind, &item.label)?;
        }
        Some(added)
    }

    pub fn annotate(&mut self, target: usize, kind: Kind, label: &str) -> Option<usize> {
        let n = self.nodes.get(target)?;
        let label = label.trim();
        if self.manual.len() >= 512 || !Self::valid_event(kind, label) {
            return None;
        }
        let anchor = self.anchor(target, &self.manual)?;
        let path = n.path.clone();
        let line = n.line;
        let id = self.node(label, kind, &path, line);
        self.edge(id, target, Relation::Mentions, line, true);
        self.manual.push(Event {
            kind,
            label: label.to_owned(),
            target,
            anchor,
        });
        Some(id)
    }

    pub fn shortest_path(
        &self,
        start: usize,
        end: usize,
        confirmed_only: bool,
    ) -> Option<Vec<usize>> {
        self.nodes.get(start)?;
        self.nodes.get(end)?;
        if start == end {
            return Some(vec![]);
        }
        // Shared file containment or membership in the same commit is
        // useful structure, but is not evidence that two functions call
        // one another. Prefer an actual semantic path when one exists.
        self.walk(start, end, confirmed_only, true)
            .or_else(|| self.walk(start, end, confirmed_only, false))
    }
    fn walk(
        &self,
        start: usize,
        end: usize,
        confirmed_only: bool,
        semantic: bool,
    ) -> Option<Vec<usize>> {
        let mut seen = vec![None; self.nodes.len()];
        let mut queue = VecDeque::from([start]);
        while let Some(i) = queue.pop_front() {
            for eid in self.adjacent(i) {
                let e = &self.edges[eid];
                if confirmed_only && e.inferred {
                    continue;
                }
                let next = e.other(i);
                if semantic
                    && next != end
                    && matches!(self.nodes[next].kind, Kind::File | Kind::Commit)
                {
                    continue;
                }
                if next == start || seen[next].is_some() {
                    continue;
                }
                seen[next] = Some(eid);
                if next == end {
                    let mut path = Vec::new();
                    let mut at = end;
                    while at != start {
                        let edge = seen[at]?;
                        path.push(edge);
                        at = self.edges[edge].other(at);
                    }
                    path.reverse();
                    return Some(path);
                }
                queue.push_back(next);
            }
        }
        None
    }
    /// Reverse dependency walk. A confirmed path outranks a shorter
    /// speculative path. A static test reference is not a runtime coverage claim.
    pub fn impact(&self, changed: usize) -> Vec<Impact> {
        if changed >= self.nodes.len() {
            return vec![];
        }
        let mut seen = BTreeMap::new();
        let mut queue = VecDeque::from([(changed, 0usize, false)]);
        while let Some((id, depth, tentative)) = queue.pop_front() {
            if seen
                .get(&id)
                .is_some_and(|&(old, d)| (old, d) <= (tentative, depth))
            {
                continue;
            }
            seen.insert(id, (tentative, depth));
            for index in self.adjacent(id) {
                let e = &self.edges[index];
                if e.to == id && e.relation != Relation::Defines {
                    queue.push_back((e.from, depth + 1, tentative || e.inferred));
                } else if e.from == id && e.relation == Relation::Defines {
                    queue.push_back((e.to, depth + 1, tentative || e.inferred));
                } else if e.to == id
                    && e.relation == Relation::Defines
                    && self.nodes[e.from].kind == Kind::Table
                {
                    queue.push_back((e.from, depth + 1, tentative || e.inferred));
                }
            }
        }
        let mut items: Vec<_> = seen
            .into_iter()
            .map(|(id, (inferred, distance))| Impact {
                id,
                distance,
                inferred,
                test_link: self.nodes[id].kind == Kind::Test
                    || self.adjacent(id).any(|eid| {
                        let e = &self.edges[eid];
                        e.to == id && e.relation == Relation::Tests && !e.inferred
                    }),
            })
            .collect();
        items.sort_by_key(|i| (i.inferred, i.distance, i.id));
        items
    }

    /// A filtered compatibility view for existing graph layout and export code.
    pub fn as_knowledge_graph(&self) -> CodeKnowledgeGraph {
        let mut graph = CodeKnowledgeGraph::new(self.revision.clone(), None);
        graph.nodes = self
            .nodes
            .iter()
            .map(|n| KnowledgeGraphNode {
                id: n.id.to_string(),
                label: n.label.clone(),
                kind: n.kind.kg(),
                module: Some(n.boundary.clone()),
                path: Some(n.path.clone()),
                wiki_slug: None,
                metadata: BTreeMap::from([("line".into(), n.line.to_string())]),
            })
            .collect();
        graph.edges = self
            .edges
            .iter()
            .map(|e| KnowledgeGraphEdge {
                from: e.from.to_string(),
                to: e.to.to_string(),
                relation: e.relation.kg(),
                label: format!(
                    "{:?} · {}:{}{}",
                    e.relation,
                    e.path,
                    e.line,
                    if e.inferred { " ?" } else { "" }
                ),
                weight: 1,
            })
            .collect();
        graph
    }

    pub fn evidence(&self, edge: usize) -> Option<Evidence> {
        let link = self.edges.get(edge)?;
        let (from, to) = (&self.nodes[link.from], &self.nodes[link.to]);
        let locator = format!("{}:{}", link.path, link.line);
        let snippet = format!(
            "{} —{:?}→ {} ({}:{})",
            from.label, link.relation, to.label, to.path, to.line
        );
        let reason = if link.inferred {
            "Unverified association"
        } else if link.relation == Relation::Changed {
            "Observed revision delta"
        } else {
            "Static reference"
        };
        Some(Evidence {
            id: format!(
                "cg-{}",
                digest(&format!(
                    "{}|{}|{}|{}",
                    self.scope, locator, snippet, reason
                ))
            ),
            title: from.label.clone(),
            kind: "code".into(),
            revision: self.revision.clone(),
            locator,
            snippet,
            reason: reason.into(),
            score: if link.inferred { 35 } else { 100 },
            audience: "private".into(),
            ..Default::default()
        })
    }
}
