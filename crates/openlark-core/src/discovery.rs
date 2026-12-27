//! The home page, command palette and knowledge panel share this evidence index.
use crate::model::{AiCitation, WorkspaceSnapshot};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

#[derive(Clone, Serialize, Deserialize, Debug)]
#[serde(rename_all = "camelCase")]
pub struct Hit {
    pub doc_id: u64,
    pub title: String,
    pub kind: String,
    pub snippet: String,
    pub locator: String,
    pub score: usize,
    pub source_id: u64,
}
impl Hit {
    pub fn citation(self) -> AiCitation {
        AiCitation {
            source_type: self.kind,
            source_id: self.source_id,
            title: self.title,
            snippet: self.snippet,
            score: Some(self.score as f32),
            memory_id: None,
            explain: vec![self.locator, format!("doc:{}", self.doc_id)],
        }
    }
}
fn tokens(query: &str, fuzzy: bool) -> Vec<String> {
    let mut all = vec![query.to_string()];
    if fuzzy {
        for part in
            query.split(|c: char| c.is_whitespace() || "，。？！、,.?!:;()（）「」".contains(c))
        {
            if part.chars().count() >= 2 {
                all.push(part.into());
                if !part.is_ascii() {
                    let chars: Vec<char> = part.chars().collect();
                    all.extend(
                        chars
                            .windows(2)
                            .filter(|pair| pair.iter().all(|c| !c.is_ascii()))
                            .map(|x| x.iter().collect::<String>()),
                    );
                }
            }
        }
    }
    all.retain(|s| {
        !s.is_empty()
            && !matches!(
                s.as_str(),
                "关于"
                    | "分析"
                    | "请问"
                    | "如何"
                    | "什么"
                    | "帮我"
                    | "一下"
                    | "这个"
                    | "总结"
                    | "哪些"
                    | "文档"
                    | "这篇"
                    | "梳理"
                    | "the"
                    | "and"
                    | "how"
                    | "for"
                    | "what"
            )
            || s == query
    });
    all.sort_unstable();
    all.dedup();
    all.truncate(96);
    all
}
fn excerpt(value: &str, terms: &[String]) -> String {
    let lower = value.to_lowercase();
    let pos = terms
        .iter()
        .filter_map(|s| lower.find(s))
        .min()
        .unwrap_or(0);
    let first = lower[..pos].chars().count().saturating_sub(22);
    let mut chars = value.chars().skip(first);
    let mut snip: String = chars.by_ref().take(108).collect();
    if first > 0 {
        snip.insert(0, '…');
    }
    if chars.next().is_some() {
        snip.push('…');
    }
    snip
}
pub fn recent(s: &WorkspaceSnapshot) -> Vec<&crate::model::DocMeta> {
    let mut docs: Vec<_> = s
        .docs
        .iter()
        .filter(|d| !d.trashed && d.kind != "folder")
        .collect();
    docs.sort_by_key(|d| std::cmp::Reverse(s.visits.get(&d.id).copied().unwrap_or(0)));
    docs
}

pub fn search(s: &WorkspaceSnapshot, raw: &str, fuzzy: bool, limit: usize) -> Vec<Hit> {
    let q = raw
        .trim()
        .chars()
        .take(180)
        .collect::<String>()
        .to_lowercase();
    if q.is_empty() {
        return vec![];
    }
    let terms = tokens(&q, fuzzy);
    let rank = |v: &str| {
        let text = v.to_lowercase();
        if text.contains(&q) {
            return 1000;
        }
        terms
            .iter()
            .filter(|t| text.contains(t.as_str()))
            .map(|t| t.chars().count().min(10))
            .sum::<usize>()
    };
    let active: HashMap<_, _> = s
        .docs
        .iter()
        .filter(|d| !d.trashed && d.kind != "folder")
        .map(|d| (d.id, d))
        .collect();
    let mut hits: HashMap<(u64, bool), Hit> = HashMap::new();
    let mut visit = |id: u64, source: Option<(u64, &str)>, value: &str, loc: &str, bonus: usize| {
        let doc = active.get(&id);
        if doc.is_none() && (source.is_none() || s.docs.iter().any(|d| d.id == id && d.trashed)) {
            return;
        }
        let score = rank(value);
        if score == 0 {
            return;
        }
        let score = score * 4 + bonus;
        let key = (source.map_or(id, |v| v.0), source.is_some());
        if hits.get(&key).is_some_and(|h| h.score >= score) {
            return;
        }
        let title = source.map_or_else(|| doc.map_or("", |d| d.title.as_str()), |(_, t)| t);
        hits.insert(
            key,
            Hit {
                doc_id: id,
                title: title.into(),
                kind: if source.is_some() {
                    "attachment".into()
                } else {
                    doc.unwrap().kind.clone()
                },
                source_id: key.0,
                score,
                locator: loc.to_owned(),
                snippet: excerpt(value, &terms),
            },
        );
    };
    for d in active.values() {
        visit(d.id, None, &d.title, "title", if fuzzy { 0 } else { 4 });
        if !fuzzy {
            visit(d.id, None, &d.location, "location", 0);
            visit(d.id, None, &d.creator_name, "creator", 0);
        }
    }
    for doc in &s.doc_contents {
        for (line, text) in doc.markdown.lines().enumerate() {
            if !text.trim().is_empty() {
                visit(doc.doc_id, None, text, &format!("line:{line}"), 2);
            }
        }
    }
    for book in &s.sheets {
        for (tab, sheet) in book.sheets.iter().enumerate() {
            for c in &sheet.cells {
                if c.raw.is_empty() && c.computed.is_empty() {
                    continue;
                }
                let text = format!(
                    "{} · {}  {} {}",
                    sheet.title,
                    c.a1,
                    c.computed,
                    if c.raw == c.computed { "" } else { &c.raw }
                );
                visit(
                    book.doc_id,
                    None,
                    &text,
                    &format!("cell:{tab}:{}:{}", c.row, c.col),
                    3,
                );
            }
        }
    }
    for base in &s.bases {
        for r in &base.records {
            visit(
                base.doc_id,
                None,
                &format!(
                    "{} · {} · {} · {}% · {}",
                    r.title,
                    r.owner,
                    r.status.label(),
                    r.progress,
                    r.due_date
                ),
                &format!("record:{}", r.id),
                2,
            );
        }
    }
    for deck in &s.slides {
        for (i, p) in deck.pages.iter().enumerate() {
            let locator = format!("slide:{i}");
            visit(
                deck.doc_id,
                None,
                &format!("{} {} {}", p.title, p.subtitle, p.bullets.join(" ")),
                &locator,
                2,
            );
            for element in &p.elements {
                visit(deck.doc_id, None, &element.body, &locator, 2);
            }
        }
    }
    for b in &s.boards {
        for n in &b.nodes {
            visit(b.doc_id, None, &n.label, "board", 2);
        }
    }
    for a in &s.attachments {
        let source = Some((a.id, a.name.as_str()));
        visit(a.doc_id, source, &a.name, "attachment", 1);
        for line in a.extracted_text.as_deref().unwrap_or("").lines() {
            visit(a.doc_id, source, line, "attachment", 2);
        }
    }
    let mut results: Vec<_> = hits.into_values().collect();
    results.sort_by_key(|h| {
        (
            std::cmp::Reverse(h.score),
            std::cmp::Reverse(s.visits.get(&h.doc_id).copied().unwrap_or(0)),
            h.doc_id,
            h.source_id,
        )
    });
    results.truncate(limit);
    if fuzzy {
        for hit in results.iter_mut().filter(|h| h.locator == "title") {
            if let Some(d) = s.doc_contents.iter().find(|d| d.doc_id == hit.doc_id) {
                if let Some((line, body)) = d
                    .markdown
                    .lines()
                    .enumerate()
                    .find(|(_, v)| !v.trim().is_empty() && !v.starts_with('#'))
                {
                    hit.locator = format!("line:{line}");
                    hit.snippet = excerpt(body, &terms);
                }
            } else if let Some(ws) = s
                .sheets
                .iter()
                .find(|b| b.doc_id == hit.doc_id)
                .and_then(|b| b.sheets.first())
            {
                let mut meaningful = ws.cells.iter().filter(|c| !c.computed.trim().is_empty());
                if let Some(first) = meaningful.next() {
                    hit.locator = format!("cell:0:{}:{}", first.row, first.col);
                    hit.snippet = std::iter::once(first)
                        .chain(meaningful)
                        .take(8)
                        .map(|c| {
                            format!(
                                "{} {}",
                                c.a1,
                                c.computed.chars().take(24).collect::<String>()
                            )
                        })
                        .collect::<Vec<_>>()
                        .join(" · ");
                }
            }
        }
    }
    results
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn returns_evidence_not_hidden_rows() {
        let mut s = crate::seed::default_snapshot();
        let id = s.doc_contents[0].doc_id;
        s.doc_contents[0].markdown = "计划\\n航班到达时间 06:42".replace("\\n", "\n");
        let hit = &search(&s, "航班到达时间", false, 5)[0];
        assert_eq!(hit.locator, "line:1");
        assert!(hit.snippet.contains("06:42"));
        s.docs.iter_mut().find(|d| d.id == id).unwrap().trashed = true;
        assert!(search(&s, "航班到达时间", true, 5).is_empty());
        s.sheets[0].sheets[0].cells[0].computed = "unique-548".into();
        assert!(search(&s, "unique-548", false, 1)[0]
            .locator
            .starts_with("cell:"));
        let id = s.sheets[0].doc_id;
        s.visits.insert(id, 42);
        assert_eq!(recent(&s)[0].id, id);
    }
}
