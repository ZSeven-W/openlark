//! Deterministic extractive analysis. Never infer dates or people from the
//! current clock, creator, or a missing value. Ambiguities are visible.
use super::*;
use regex::Regex;
use std::sync::OnceLock;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Comparison {
    Agreement,
    Conflict,
    Missing,
    Hypothesis,
}

#[derive(Debug, Clone)]
pub struct Finding {
    pub field: String,
    pub class: Comparison,
    pub values: Vec<(usize, String)>,
    pub references: Vec<usize>,
    pub missing: Vec<usize>,
}

impl Finding {
    pub fn heading(&self, en: bool) -> String {
        let status = match (self.class, en) {
            (Comparison::Agreement, true) => "Agreement",
            (Comparison::Agreement, false) => "一致",
            (Comparison::Conflict, true) => "Conflicting values",
            (Comparison::Conflict, false) => "冲突",
            (Comparison::Missing, true) => "Missing evidence",
            (Comparison::Missing, false) => "缺失",
            (Comparison::Hypothesis, true) => "To verify",
            (Comparison::Hypothesis, false) => "待验证",
        };
        format!("{status} · {}", self.field)
    }
    pub fn summary(&self, parts: &[Section], en: bool) -> String {
        let mut rows = self
            .values
            .iter()
            .map(|(i, v)| format!("[{}] {}", i + 1, v))
            .collect::<Vec<_>>();
        for i in &self.missing {
            rows.push(format!(
                "[{}] {} · {}",
                i + 1,
                parts[*i].source.title,
                if en { "unreported" } else { "未提及" }
            ));
        }
        rows.join("  /  ")
    }
}

fn split_field(s: &str) -> Option<(&str, &str)> {
    let (name, value) = s
        .split_once([':', '：', '='])
        .or_else(|| s.split_once(" means "))
        .or_else(|| s.split_once(" 指 "))?;
    let name = name.trim_matches([' ', '-', '*', '#', '`']);
    let v = value.trim();
    (!name.is_empty() && name.chars().count() <= 60 && !v.is_empty()).then_some((name, v))
}
fn contains(text: &str, terms: &[&str]) -> bool {
    let lower = text.to_lowercase();
    terms.iter().any(|word| lower.contains(word))
}
fn tentative(value: &str) -> bool {
    contains(
        value,
        &[
            "假设",
            "待确认",
            "待验证",
            "可能",
            "预计",
            "如果",
            "？",
            "?",
            "pending",
            "hypothesis",
            "maybe",
            "assume",
            "could ",
            "tbd",
        ],
    )
}
fn normalize(value: &str) -> String {
    automation::parse_day(value)
        .unwrap_or_else(|| value.trim_matches(['.', '。', ' ']).to_lowercase())
}

fn source_key(e: &Evidence) -> String {
    if e.doc_id > 0 {
        format!("doc:{}", e.doc_id)
    } else {
        format!("{}:{}", e.title, e.revision)
    }
}

/// One row per field. Empty cells mean the selected excerpt lacks a value,
/// not that the entire original document denied it.
pub fn compare(parts: &[Section], en: bool) -> Vec<Finding> {
    let mut documents = BTreeMap::new();
    let mut fields = BTreeMap::<String, Vec<(usize, String)>>::new();
    let mut inferred = vec![];
    for (i, p) in parts.iter().enumerate() {
        let e = &p.source;
        documents.entry(source_key(e)).or_insert(i);
        let line = e.snippet.trim();
        if let Some((field, val)) = split_field(line) {
            fields
                .entry(field.to_lowercase())
                .or_default()
                .push((i, short(val, 220)));
        } else {
            let source = automation::Source {
                anchor: automation::Anchor {
                    doc: e.doc_id,
                    location: automation::Location::Line(i),
                },
                title: e.title.clone(),
                revision: 0,
                text: line.to_string(),
                heading: String::new(),
            };
            let facts = automation::facts(&[source]);
            if facts.is_empty() || tentative(line) {
                inferred.push(i);
            }
            for fact in facts.into_iter().take(4) {
                fields.entry(fact.label).or_default().push((i, fact.text));
            }
        }
    }
    let mut out = vec![];
    for (field, values) in fields.into_iter().take(32) {
        let sources = values
            .iter()
            .map(|(i, _)| source_key(&parts[*i].source))
            .collect::<BTreeSet<_>>();
        let variants = values
            .iter()
            .map(|(_, s)| normalize(s))
            .collect::<BTreeSet<_>>();
        let pending = values
            .iter()
            .any(|(i, _)| tentative(&parts[*i].source.snippet));
        let missing = documents
            .iter()
            .filter_map(|(k, i)| (!sources.contains(k)).then_some(*i))
            .collect::<Vec<_>>();
        let class = if pending || documents.len() == 1 {
            Comparison::Hypothesis
        } else if variants.len() > 1 && sources.len() > 1 {
            Comparison::Conflict
        } else if !missing.is_empty() {
            Comparison::Missing
        } else {
            Comparison::Agreement
        };
        let mut references = values
            .iter()
            .map(|v| v.0)
            .chain(missing.iter().copied())
            .collect::<Vec<_>>();
        references.sort_unstable();
        references.dedup();
        out.push(Finding {
            field,
            class,
            values,
            references,
            missing,
        });
    }
    for i in inferred {
        out.push(Finding {
            field: if en {
                "Unstructured claim"
            } else {
                "待核实陈述"
            }
            .into(),
            class: Comparison::Hypothesis,
            values: vec![(i, short(&parts[i].source.snippet, 180))],
            references: vec![i],
            missing: vec![],
        })
    }
    out.sort_by_key(|item| match item.class {
        Comparison::Conflict => 0,
        Comparison::Missing => 1,
        Comparison::Hypothesis => 2,
        Comparison::Agreement => 3,
    });
    out
}

fn people(text: &str) -> impl Iterator<Item = &str> {
    static PEOPLE: OnceLock<Regex> = OnceLock::new();
    PEOPLE.get_or_init(||Regex::new(
        r"(?i)(?:(?:负责人|责任人|主持人|审批人|决策人|复核人|\bowner|\bassignee|\blead|\bapprover|\breviewer)(?:\s*[：:=]\s*|\s+)@?|(?:^|[\s,，、(（])@)([\p{L}_][\p{L}\d_·-]{0,31})"
    ).unwrap()).captures_iter(text)
        .filter_map(|m| m.get(1).map(|v| v.as_str()))
        .filter(|name| !matches!(name.to_lowercase().as_str(), "unknown" | "tbd" | "pending" | "待定" | "待确认" | "未指定"))
}

pub(super) fn person(text: &str) -> Option<&str> {
    people(text).next()
}

/// Group only explicit names and mentions. Keep individual citations so two
/// people with the same label are never presented as an identified account.
pub fn timeline_index(parts: &[Section], en: bool) -> Vec<Row> {
    let mut names = BTreeMap::<&str, Vec<usize>>::new();
    let mut decisions = vec![];
    for (index, part) in parts.iter().enumerate() {
        if part.decision {
            decisions.push(index);
        }
        for name in people(&part.source.snippet)
            .take(8)
            .collect::<BTreeSet<_>>()
        {
            names.entry(name).or_default().push(index);
        }
    }
    let entry = |heading: String, indices: Vec<usize>| {
        let mut text = vec![];
        let mut refs = vec![];
        for i in indices {
            let p = &parts[i];
            let date = p
                .date
                .as_deref()
                .unwrap_or(if en { "Undated" } else { "日期未注明" });
            text.push(format!(
                "[{}] {date} · {}",
                i + 1,
                short(&p.source.title, 45)
            ));
            refs.push(format!("[{}]", i + 1));
        }
        Row {
            heading,
            text: text.join("  /  "),
            citation: refs.join(" "),
        }
    };
    let mut rows = vec![];
    if !decisions.is_empty() {
        rows.push(entry(
            if en { "Decision index" } else { "决策索引" }.into(),
            decisions,
        ));
    }
    for (name, indices) in names {
        let label = if en { "Mentioned" } else { "提及人物" };
        rows.push(entry(format!("{label} · {name}"), indices));
    }
    rows
}

pub(super) fn section(e: &Evidence, kind: Kind, audience: Audience, en: bool) -> Section {
    let quote = e.snippet.trim();
    let subject = short(&e.title, 60);
    let date = automation::mentioned_date(quote);
    let decision = contains(
        quote,
        &[
            "决定", "定为", "同意", "决议", "批准", "采用", "发布", "approved", "decision",
            "accepted", "resolved", "agreed",
        ],
    );
    let risk = contains(
        quote,
        &[
            "风险", "退回", "失败", "延迟", "阻塞", "延期", "回滚", "risk", "delay", "fail",
            "blocker", "rollback",
        ],
    );
    let tr = |zh: &'static str, eng: &'static str| if en { eng } else { zh };
    let label = if tentative(quote) && decision {
        tr("待确认决策", "Tentative decision")
    } else if risk {
        tr("风险", "Risk")
    } else if decision {
        tr("决策", "Decision")
    } else if tentative(quote) {
        tr("待验证", "To verify")
    } else {
        tr("依据", "Evidence")
    };
    let pair = split_field(quote);
    let key = pair.map(|p| p.0).unwrap_or(&subject);
    let (heading, generated) = match kind {
        Kind::Faq => {
            let q = if en {
                format!("What does the source say about {key}?")
            } else {
                format!("关于「{key}」，材料中怎么说？")
            };
            (q, quote.into())
        }
        Kind::Tasks => {
            let owner = person(quote).unwrap_or_else(|| tr("待认领", "Unassigned"));
            let title = date
                .as_deref()
                .map(|day| format!("{day} · {owner}"))
                .unwrap_or_else(|| owner.into());
            (title, format!("{} · {quote}", tr("核对", "Review")))
        }
        Kind::Glossary => {
            if let Some((term, definition)) = pair {
                (term.to_string(), definition.into())
            } else {
                (
                    subject,
                    format!(
                        "{} · {quote}",
                        tr(
                            "原文语境，定义待确认",
                            "Context only, definition unverified"
                        )
                    ),
                )
            }
        }
        Kind::Timeline => {
            let mut title = format!(
                "{} · {label}",
                date.as_deref()
                    .unwrap_or_else(|| tr("日期未注明", "Undated"))
            );
            if let Some(owner) = person(quote) {
                title.push_str(" · ");
                title.push_str(owner);
            }
            (title, quote.into())
        }
        Kind::Comparison => (subject, quote.into()),
        Kind::Brief => {
            let heading = match audience {
                Audience::Research if e.kind == "code" => format!("{subject} · {}", e.locator),
                Audience::Product => format!("{label} · {subject}"),
                _ => subject,
            };
            (heading, quote.into())
        }
    };
    Section {
        source: e.clone(),
        heading,
        generated,
        manual: None,
        date,
        decision,
        risk,
    }
}
