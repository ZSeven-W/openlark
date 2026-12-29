use super::*;
use crate::knowledge::links;
use sources::Docs;
use std::collections::{BTreeMap, HashSet};

#[derive(Clone, Debug, Default)]
pub struct Answer {
    pub question: String,
    pub hits: Vec<Evidence>,
    pub conflicts: Vec<Conflict>,
    pub unknown: Vec<String>,
    pub searched: Vec<String>,
    pub owners: Vec<(String, String)>,
}
#[derive(Clone, Debug)]
pub struct Conflict {
    pub key: String,
    pub left: usize,
    pub right: usize,
}

impl Answer {
    /// Each line is an exact extract from a versioned source. Do not make a
    /// claim from a title, an expired record or a model-generated summary.
    pub fn markdown(&self) -> String {
        let mut body = format!("## {}\n\n### 原文依据\n", self.question);
        for (i, e) in self.hits.iter().enumerate() {
            body.push_str(&format!(
                "\n> {} [{}]\n",
                e.snippet.replace('\n', "\n> "),
                i + 1
            ))
        }
        if !self.conflicts.is_empty() {
            body.push_str("\n### 待核对\n");
            for c in &self.conflicts {
                body.push_str(&format!(
                    "- {} [{}] ↔ [{}]\n",
                    c.key,
                    c.left + 1,
                    c.right + 1
                ))
            }
        }
        if !self.unknown.is_empty() {
            body.push_str(&format!("\n### 待补充\n\n{}\n", self.unknown.join(" · ")))
        }
        body.push_str("\n### 来源\n");
        for (i, e) in self.hits.iter().enumerate() {
            body.push_str(&format!(
                "\n[{}] {} · {} · {} · {}{}\n",
                i + 1,
                e.title,
                e.locator,
                e.revision,
                e.id,
                if e.stale { " · 历史版本" } else { "" }
            ));
        }
        body
    }
}

#[derive(Default)]
struct Terms {
    raw: String,
    words: BTreeSet<String>,
    semantic: BTreeSet<String>,
}
fn normalized(s: &str) -> String {
    s.trim()
        .trim_matches(['?', '？', '。', '.', '！', '!'])
        .to_lowercase()
}
fn cjk(c: char) -> bool {
    matches!(c,'\u{3400}'..='\u{9fff}'|'\u{3040}'..='\u{30ff}'|'\u{ac00}'..='\u{d7af}')
}
impl Terms {
    fn new(raw: &str) -> Self {
        let raw = normalized(raw);
        let mut words = BTreeSet::new();
        for token in raw.split(|c: char| !c.is_alphanumeric() && c != '_') {
            if token.is_empty() {
                continue;
            }
            for term in token.split('_').chain([token]) {
                let chars = term.chars().collect::<Vec<_>>();
                if chars.len() > 1
                    || (chars.len() == 1 && (term == raw || chars[0].is_ascii_digit()))
                {
                    words.insert(term.to_string());
                }
                if chars.iter().any(|x| cjk(*x)) {
                    for pair in chars.windows(2).filter(|p| p.iter().all(|c| cjk(*c))) {
                        words.insert(pair.iter().collect::<String>());
                    }
                    for word in term.split(cjk).filter(|w| !w.is_empty()) {
                        words.insert(word.to_string());
                    }
                }
            }
        }
        words.retain(|w| {
            !matches!(
                w.as_str(),
                "the"
                    | "of"
                    | "what"
                    | "on"
                    | "an"
                    | "are"
                    | "in"
                    | "did"
                    | "for"
                    | "from"
                    | "was"
                    | "is"
                    | "when"
                    | "where"
                    | "who"
                    | "does"
                    | "how"
                    | "why"
                    | "do"
                    | "and"
                    | "this"
                    | "with"
                    | "to"
                    | "help"
                    | "please"
                    | "that"
                    | "的"
                    | "什么"
                    | "是什"
                    | "怎么"
                    | "哪些"
                    | "如何"
                    | "时候"
                    | "一下"
                    | "有什"
                    | "多少"
                    | "是多"
                    | "几号"
                    | "请问"
                    | "总结"
                    | "这份"
                    | "已知"
                    | "问题"
                    | "我的"
                    | "是否"
                    | "这个"
                    | "哪里"
                    | "谁是"
                    | "是谁"
                    | "分析"
                    | "目前"
                    | "文档"
                    | "请帮"
                    | "帮我"
            )
        });
        let mut semantic = BTreeSet::new();
        // Small bilingual index expansion; dense lexical features rerank only
        // passages with explicit alignments to avoid unrelated hash collisions.
        for cluster in [
            "launch release rollout 上线 发布 发版",
            "cost budget expense pricing 预算 成本 费用 报价",
            "deadline schedule milestone due 截止 排期 期限 日期",
            "owner maintainer assignee 负责人 责任人 负责",
            "revenue sales 营收 收入 销售额",
            "permission privilege authorization access 权限 授权 鉴权",
            "mitigation fallback rollback 回滚 恢复 回退",
            "defect incident bug 故障 缺陷 问题",
            "test coverage regression 测试 回归 覆盖",
            "security privacy 安全 隐私",
            "risk blocker 风险 阻塞",
            "decision agreement conclusion 决议 结论 决策",
        ] {
            if cluster.split_whitespace().any(|v| words.contains(v)) {
                semantic.extend(
                    cluster
                        .split_whitespace()
                        .filter(|v| !words.contains(*v))
                        .map(str::to_owned),
                )
            }
        }
        Self {
            raw,
            words,
            semantic,
        }
    }
    fn score(&self, value: &str) -> usize {
        if self.words.is_empty() {
            return 0;
        }
        let mut score = 0;
        if !self.raw.is_empty() && value.contains(&self.raw) {
            score += 110
        }
        for word in &self.words {
            if value.contains(word) {
                score += 12 + word.chars().count().min(14) * 3;
            }
        }
        score
    }
    fn rank(&self, row: &Row, title_weight: usize, linked: bool) -> Option<(usize, String)> {
        let line = row.text.to_lowercase();
        let direct = self.score(&line);
        let expanded = self.semantic.iter().any(|v| line.contains(v));
        let code = self.raw.contains('_') || self.raw.contains("::");
        if direct == 0 && !expanded && title_weight == 0 {
            return None;
        }
        let semantic = (crate::rag::embedding_score(&self.raw, &line) * 15.) as usize;
        let exact_symbol = code && line.contains(&self.raw);
        let score = direct
            + title_weight.min(60)
            + semantic
            + if linked { 18 } else { 0 }
            + if expanded { 12 } else { 0 }
            + if exact_symbol { 50 } else { 0 };
        let mut reasons = vec![];
        if direct > 0 {
            reasons.push(if exact_symbol { "symbol" } else { "text" })
        }
        if title_weight > 0 {
            reasons.push("title")
        }
        if expanded || semantic >= 8 {
            reasons.push("related")
        }
        if linked {
            reasons.push("link")
        }
        Some((score, reasons.join(" + ")))
    }
}

fn prefix(w: u64, b: &str, src: &str) -> String {
    format!(
        "nb:{}:",
        digest(&serde_json::to_string(&(w, b, src)).unwrap_or_default())
    )
}
fn ref_id(w: u64, b: &str, src: &str, loc: &str) -> String {
    format!("{}{}", prefix(w, b, src), digest(loc))
}
fn includes_scope(s: &WorkspaceSnapshot, w: u64, id: &str) -> Option<Book> {
    if !work(s, w) {
        return None;
    }
    if !id.is_empty() {
        return Library::read(s, w)
            .books
            .into_iter()
            .find(|b| b.id == id && b.valid());
    }
    let docs = Docs::new(s, w);
    let lib = Library::read(s, w);
    let mut notes = lib
        .saved
        .into_iter()
        .map(|n| n.doc_id)
        .collect::<HashSet<_>>();
    for gap in lib.gaps {
        notes.insert(gap.doc);
        if let Some(board) = gap.board() {
            notes.insert(board);
        }
    }
    let sources = s
        .docs
        .iter()
        .filter(|d| !notes.contains(&d.id) && docs.available(d.id).is_some())
        .map(|d| Source {
            id: format!("doc-{}", d.id),
            doc_id: d.id,
            title: d.title.clone(),
            included: true,
            ..Default::default()
        })
        .collect();
    Some(Book {
        scope: "private".into(),
        sources,
        ..Default::default()
    })
}

pub(super) fn resolve(s: &WorkspaceSnapshot, w: u64, id: &str, e: &Evidence) -> Option<Edition> {
    if crate::hub::quality::muted(s, w).contains(&(e.id.clone(), e.revision.clone())) {
        return None;
    }
    let b = includes_scope(s, w, id)?;
    if b.scope != e.audience || e.id.is_empty() {
        return None;
    }
    let src = b
        .sources
        .iter()
        .find(|v| v.included && v.doc_id == e.doc_id && ref_id(w, id, &v.id, &e.locator) == e.id)?;
    let (title, entry, changed) = Docs::new(s, w).for_source(src, &b)?;
    if entry.revision != e.revision
        || !entry.error.is_empty()
        || e.title != title
        || entry.kind != e.kind
        || changed != e.stale
    {
        return None;
    }
    entry
        .rows
        .iter()
        .find(|r| r.locator == e.locator && r.text == e.snippet)?;
    Some(entry)
}

pub fn verify(s: &WorkspaceSnapshot, w: u64, id: &str, e: &Evidence) -> bool {
    resolve(s, w, id, e).is_some()
}

pub fn recall(s: &WorkspaceSnapshot, w: u64, id: &str, query: &str, limit: usize) -> Vec<Evidence> {
    lookup(s, w, id, query, limit, false).hits
}
pub fn ask(s: &WorkspaceSnapshot, w: u64, id: &str, query: &str, limit: usize) -> Answer {
    lookup(s, w, id, query, limit, true)
}

struct Candidate {
    key: String,
    hit: Evidence,
    author: String,
    date: String,
}

fn lookup(
    s: &WorkspaceSnapshot,
    w: u64,
    id: &str,
    query: &str,
    limit: usize,
    include_fixed: bool,
) -> Answer {
    let question = query.trim().chars().take(480).collect::<String>();
    let mut out = Answer {
        question,
        ..Default::default()
    };
    let Some(b) = includes_scope(s, w, id) else {
        return out;
    };
    let adjusted = crate::hub::evolution::tune(s, w, id, &out.question);
    let muted = crate::hub::quality::muted(s, w);
    let terms = Terms::new(&adjusted);
    if terms.raw.is_empty() || limit == 0 {
        return out;
    }
    let docs = Docs::new(s, w);
    let mut results = vec![];
    let mut seen = HashSet::new();
    let mut neighbors = HashSet::new();
    let limit = limit.min(100);
    for src in b.sources.iter().filter(|v| v.included) {
        let Some((title, v, stale)) = docs.for_source(src, &b) else {
            continue;
        };
        if !v.error.is_empty() || (stale && !include_fixed) {
            continue;
        }
        out.searched.push(title.clone());
        let title_weight = terms.score(&title.to_lowercase()) / 2;
        if !seen.insert((src.doc_id, v.revision.clone())) {
            continue;
        }
        let mut local = vec![];
        for row in &v.rows {
            if !muted.is_empty()
                && muted.contains(&(ref_id(w, id, &src.id, &row.locator), v.revision.clone()))
            {
                continue;
            }
            let linked = (v.kind == "doc" || v.kind == "markdown") && row.text.contains("[[");
            let links = if linked {
                links::inline(&row.text)
            } else {
                vec![]
            };
            let edge = links
                .iter()
                .any(|link| terms.score(&link.target.to_lowercase()) > 0);
            let Some((score, reason)) = terms.rank(row, title_weight, edge) else {
                continue;
            };
            if !links.is_empty() {
                neighbors.extend(links.into_iter().map(|l| l.target.to_lowercase()))
            }
            local.push((score, reason, row));
        }
        local.sort_by_key(|item| std::cmp::Reverse(item.0));
        for (score, reason, r) in local.into_iter().take(limit.min(5)) {
            let hit = Evidence {
                id: ref_id(w, id, &src.id, &r.locator),
                doc_id: src.doc_id,
                title: title.clone(),
                kind: v.kind.clone(),
                revision: v.revision.clone(),
                locator: r.locator.clone(),
                snippet: r.text.clone(),
                score,
                reason,
                stale,
                audience: b.scope.clone(),
            };
            results.push(Candidate {
                key: src.id.clone(),
                hit,
                author: v.owner.clone(),
                date: v.date.clone(),
            });
        }
    }
    for item in &mut results {
        if neighbors.contains(&item.hit.title.to_lowercase()) {
            item.hit.score += 25;
            item.hit.reason.push_str(" + graph");
        }
        if item.hit.stale {
            item.hit.score /= 2;
        }
    }
    results.sort_by(|a, b| b.hit.score.cmp(&a.hit.score).then(a.hit.id.cmp(&b.hit.id)));
    let mut shown = HashSet::new();
    let (first, rest): (Vec<_>, Vec<_>) = results
        .into_iter()
        .partition(|x| shown.insert(x.key.clone()));
    for candidate in first.into_iter().chain(rest).take(limit) {
        out.hits.push(candidate.hit);
        out.owners.push((candidate.author, candidate.date));
    }
    out.conflicts = conflicts(&out.hits);
    for claim in out
        .question
        .split(['?', '？', ';', '；'])
        .filter(|v| !v.trim().is_empty())
    {
        let q = Terms::new(claim);
        if !out.hits.iter().any(|e| {
            !e.stale
                && q.rank(
                    &Row {
                        locator: String::new(),
                        text: e.snippet.clone(),
                    },
                    q.score(&e.title.to_lowercase()) / 2,
                    false,
                )
                .is_some()
        }) {
            out.unknown.push(claim.trim().to_owned())
        }
    }
    out
}
fn conflicts(hits: &[Evidence]) -> Vec<Conflict> {
    let mut values: BTreeMap<String, (usize, String)> = BTreeMap::new();
    let mut reports = vec![];
    for (i, h) in hits.iter().enumerate() {
        if let Some((lhs, rhs)) = h.snippet.split_once([':', '：', '=']) {
            let key = lhs.trim_matches([' ', '-', '*', '#']).to_lowercase();
            let val = normalized(rhs);
            if key.is_empty() || val.is_empty() || key.chars().count() > 64 {
                continue;
            }
            if let Some((other, other_val)) = values.get(&key) {
                if &val != other_val
                    && (hits[*other].title != h.title || hits[*other].doc_id != h.doc_id)
                {
                    reports.push(Conflict {
                        key,
                        left: *other,
                        right: i,
                    });
                }
            } else {
                values.insert(key, (i, val));
            }
        }
    }
    reports
}

/// Resolve a stable source/locator pair against the currently selected,
/// live source. Callers must still review any changed draft before applying it.
pub fn latest(s: &WorkspaceSnapshot, w: u64, id: &str, key: &str) -> Option<Evidence> {
    let book = includes_scope(s, w, id)?;
    let src = book
        .sources
        .iter()
        .find(|v| v.included && key.starts_with(&prefix(w, id, &v.id)))?;
    let (title, v, changed) = Docs::new(s, w).for_source(src, &book)?;
    if changed
        || !v.error.is_empty()
        || crate::hub::quality::muted(s, w).contains(&(key.to_owned(), v.revision.clone()))
    {
        return None;
    }
    let row = v
        .rows
        .iter()
        .find(|r| ref_id(w, id, &src.id, &r.locator) == key)?;
    Some(Evidence {
        id: key.into(),
        doc_id: src.doc_id,
        title,
        kind: v.kind,
        revision: v.revision,
        locator: row.locator.clone(),
        snippet: row.text.clone(),
        reason: "same source and location".into(),
        audience: book.scope,
        ..Default::default()
    })
}
pub fn current_refs(s: &WorkspaceSnapshot, w: u64, id: &str) -> BTreeSet<(String, String)> {
    let mut current = BTreeSet::new();
    let Some(book) = includes_scope(s, w, id) else {
        return current;
    };
    let muted = crate::hub::quality::muted(s, w);
    let docs = Docs::new(s, w);
    for source in book.sources.iter().filter(|src| src.included) {
        let Some((_, entry, false)) = docs.for_source(source, &book) else {
            continue;
        };
        if !entry.error.is_empty() {
            continue;
        }
        let prefix = prefix(w, id, &source.id);
        for row in entry.rows {
            let pair = (
                format!("{prefix}{}", digest(&row.locator)),
                entry.revision.clone(),
            );
            if !muted.contains(&pair) {
                current.insert(pair);
            }
        }
    }
    current
}
