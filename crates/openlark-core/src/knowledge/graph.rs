use super::{links::Link, Index, Issue};
use sha2::{Digest, Sha256};
use std::collections::{BTreeSet, VecDeque};
use std::ops::Range;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Relation {
    Reference,
    Dependency,
    Task,
    Delivery,
}
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct Edge {
    pub from: u64,
    pub to: u64,
    pub line: usize,
    pub kind: Relation,
}
#[derive(Default)]
pub struct Graph {
    pub edges: Vec<Edge>,
    pub broken: Vec<(u64, Link, Issue)>,
    pub isolated: BTreeSet<u64>,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Mention {
    pub key: String,
    pub from: u64,
    pub to: u64,
    pub range: Range<usize>,
    pub excerpt: String,
    pub original: String,
    pub line: usize,
}

/// Bound the visible neighborhood. The first hop can be narrowed to a
/// selected paragraph; inbound links still count as adjacent references.
impl Graph {
    pub fn local(&self, id: u64, line: Option<usize>, hops: usize) -> Vec<&Edge> {
        let mut queue = VecDeque::from([(id, 0)]);
        let mut seen = BTreeSet::from([id]);
        let mut found = BTreeSet::new();
        while let Some((item, depth)) = queue.pop_front() {
            if depth >= hops.min(2) {
                continue;
            }
            for edge in &self.edges {
                if edge.from != item && edge.to != item {
                    continue;
                }
                if edge.from == id && line.is_some_and(|v| v != edge.line) {
                    continue;
                }
                found.insert(edge);
                let peer = if edge.from == item {
                    edge.to
                } else {
                    edge.from
                };
                if seen.insert(peer) {
                    queue.push_back((peer, depth + 1))
                }
            }
        }
        found.into_iter().collect()
    }
}

fn boundary(a: Option<char>, b: Option<char>) -> bool {
    let word = |c: char| c.is_ascii_alphanumeric() || c == '_';
    !(a.is_some_and(word) && b.is_some_and(word))
}
impl Index<'_> {
    pub fn graph(&self) -> Graph {
        let mut g = Graph {
            isolated: self.pages.keys().copied().collect(),
            ..Graph::default()
        };
        for (&from, p) in &self.pages {
            let mut visit = |link: &Link, kind| match self.resolve(from, link) {
                Ok(target) => {
                    if target.id != from {
                        g.isolated.remove(&target.id);
                        g.isolated.remove(&from);
                        g.edges.push(Edge {
                            from,
                            to: target.id,
                            line: link.line,
                            kind,
                        });
                    }
                }
                Err(issue) => g.broken.push((from, link.clone(), issue)),
            };
            for link in &p.doc.links {
                if link.target.starts_with('?') {
                    continue;
                }
                let line = p.text[..link.range.start]
                    .rsplit('\n')
                    .next()
                    .unwrap_or_default()
                    .trim_start();
                let kind = if link.range.start < p.doc.properties.body {
                    Relation::Dependency
                } else if p.meta.kind == "slides"
                    || p.doc
                        .tags
                        .iter()
                        .any(|tag| matches!(tag.as_str(), "交付" | "delivery"))
                {
                    Relation::Delivery
                } else if p.meta.kind == "base"
                    || line.starts_with("- [")
                    || p.doc.properties.fields.contains_key("due")
                {
                    Relation::Task
                } else if line.starts_with("depends:") || line.starts_with("依赖") || link.embed {
                    Relation::Dependency
                } else {
                    Relation::Reference
                };
                visit(link, kind);
            }
        }
        g
    }

    pub fn mentions(&self, id: u64, ignored: &BTreeSet<String>, limit: usize) -> Vec<Mention> {
        let Some(target) = self.pages.get(&id) else {
            return vec![];
        };
        let mut names = target
            .aliases
            .iter()
            .map(String::as_str)
            .chain(std::iter::once(super::stem(&target.meta.title)))
            .filter(|s| !s.is_empty() && s.len() <= 512)
            .collect::<Vec<_>>();
        names.sort_by_key(|n| std::cmp::Reverse(n.len()));
        let mut found = vec![];
        for (&from, page) in &self.pages {
            if from == id || page.meta.kind != "doc" || page.path.ends_with(".base") {
                continue;
            }
            let mut seen = Vec::<Range<usize>>::new();
            for plain in &page.doc.plain {
                let line = &page.text[plain.clone()];
                for name in &names {
                    for (i, value) in line.match_indices(*name) {
                        let range = i + plain.start..i + plain.start + name.len();
                        let before = &line[..i];
                        let after = &line[i + name.len()..];
                        if !boundary(before.chars().next_back(), name.chars().next())
                            || !boundary(name.chars().next_back(), after.chars().next())
                            || before.rfind('[') > before.rfind(']')
                            || before.rfind("](") > before.rfind(')')
                            || before.split_whitespace().next_back().is_some_and(|s| {
                                s.contains("://") && !before.ends_with(char::is_whitespace)
                            })
                            || seen
                                .iter()
                                .any(|r| r.start < range.end && range.start < r.end)
                        {
                            continue;
                        }
                        seen.push(range.clone());
                        let mut h = Sha256::new();
                        h.update(format!("{from}/{id}/{}/", range.start));
                        h.update(line.as_bytes());
                        let key = format!("{:x}", h.finalize());
                        if ignored.contains(&key) {
                            continue;
                        }
                        if found.len() >= limit {
                            return found;
                        }
                        let mut prefix = before.chars().rev().take(22).collect::<Vec<_>>();
                        prefix.reverse();
                        let excerpt = format!(
                            "{}{}{}",
                            prefix.iter().collect::<String>(),
                            value,
                            after.chars().take(35).collect::<String>()
                        );
                        let line_number = page.text[..range.start].matches('\n').count();
                        found.push(Mention {
                            from,
                            to: id,
                            range,
                            excerpt,
                            original: value.into(),
                            key,
                            line: line_number,
                        });
                    }
                }
            }
        }
        found
    }
}
