use super::{compact, digest, fingerprint, Chapter, Evidence};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Question {
    pub prompt: String,
    pub answers: Vec<String>,
    pub correct: usize,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Link {
    pub target: usize,
    pub shared: String,
    pub contrast: bool,
}

/// Store progress only as digests. A recomputed excerpt with a changed
/// revision never inherits an answer keyed to the previous wording.
#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Review {
    pub misses: BTreeSet<String>,
    known: BTreeMap<String, String>,
    pub mastered: BTreeSet<String>,
}

fn anchor(e: &Evidence) -> String {
    digest(&format!(
        "{}|{}|{}",
        e.doc_id,
        if e.doc_id == 0 { &e.title } else { "" },
        e.locator
    ))
}

impl Review {
    pub fn answer(&mut self, e: &Evidence, correct: bool) {
        let k = fingerprint(e);
        if self.known.len() >= 2048 && !self.known.contains_key(&anchor(e)) {
            if let Some((_, old)) = self.known.pop_first() {
                self.mastered.remove(&old);
                self.misses.remove(&old);
            }
        }
        if let Some(old) = self.known.insert(anchor(e), k.clone()) {
            self.mastered.remove(&old);
            self.misses.remove(&old);
        }
        if correct {
            self.mastered.insert(k);
        } else {
            self.misses.insert(k);
        }
    }
    pub fn changed(&self, e: &Evidence) -> bool {
        self.known
            .get(&anchor(e))
            .is_some_and(|k| k != &fingerprint(e))
    }
    pub fn needs_review(&self, e: &Evidence) -> bool {
        self.changed(e) || self.misses.contains(&fingerprint(e))
    }
}

fn terms(text: &str) -> BTreeSet<String> {
    let mut terms = BTreeSet::new();
    for part in text.split(|c: char| !c.is_alphanumeric() && c != '_') {
        if part.is_ascii() {
            let lower = part.to_lowercase();
            if lower.len() >= 3
                && !matches!(
                    lower.as_str(),
                    "the"
                        | "that"
                        | "with"
                        | "for"
                        | "and"
                        | "from"
                        | "was"
                        | "this"
                        | "have"
                        | "must"
                )
            {
                terms.insert(lower);
            }
        } else {
            let chars: Vec<_> = part.chars().take(256).collect();
            for win in chars.windows(2) {
                let term: String = win.iter().collect();
                if !matches!(term.as_str(), "我们" | "数据" | "可以" | "一个" | "中的") {
                    terms.insert(term);
                }
            }
        }
    }
    terms
}

fn negated(text: &str) -> bool {
    let value = text.to_lowercase();
    [
        "不得",
        "禁止",
        "不能",
        "不可",
        "无效",
        "反例",
        "例外",
        "并非",
        "除非",
        " not ",
        " never ",
        "except",
        "cannot",
        "denied",
        "counterexample",
    ]
    .iter()
    .any(|s| value.contains(s))
}

/// Lexical hints are explicitly presented as associations to inspect, not
/// proof of dependency. No nodes can be added from outside this lesson.
pub fn connections(chapters: &[Chapter], index: usize) -> Vec<Link> {
    let Some(from) = chapters.get(index) else {
        return vec![];
    };
    let keys = terms(&from.source.snippet);
    let mut links = vec![];
    for (target, item) in chapters.iter().enumerate() {
        if target == index || item.source.stale {
            continue;
        }
        let peer = terms(&item.source.snippet);
        let words = keys
            .intersection(&peer)
            .take(3)
            .cloned()
            .collect::<Vec<_>>();
        let explicit = from
            .source
            .snippet
            .contains(&format!("[[{}]]", item.source.title));
        if explicit || !words.is_empty() {
            links.push(Link {
                target,
                shared: if explicit {
                    format!("[[{}]]", compact(&item.source.title, 30))
                } else {
                    words.join(" · ")
                },
                contrast: negated(&item.source.snippet) != negated(&from.source.snippet),
            });
        }
    }
    links
}

fn blank(source: &str) -> String {
    if let Some(n) = source
        .split(|c: char| !c.is_numeric() && c != '.')
        .find(|s| s.chars().any(|c| c.is_numeric()))
    {
        return n.trim_matches('.').chars().take(24).collect();
    }
    if let Some(word) = source
        .split(|c: char| !c.is_alphanumeric() && c != '_')
        .filter(|s| s.is_ascii() && s.len() > 3)
        .max_by_key(|s| s.len())
    {
        return word.chars().take(32).collect();
    }
    let parts = source.split(|c: char| !c.is_alphanumeric());
    if let Some(word) = parts
        .max_by_key(|s| s.chars().count())
        .filter(|s| !s.is_empty())
    {
        return word.chars().take(4).collect();
    }
    source.chars().take(4).collect()
}

/// Build a grounded cloze task. Distractors are drawn from other visible
/// sources first. Correctness is checked against the actual source excerpt.
pub fn question(chapters: &[Chapter], idx: usize, zh: bool) -> Option<Question> {
    let chapter = chapters.get(idx)?;
    let source = compact(&chapter.source.snippet, 145);
    let correct_text = blank(&source);
    if correct_text.is_empty() {
        return None;
    }
    let prompt = source.replacen(&correct_text, "＿＿＿", 1);
    let mut answers = vec![correct_text.clone()];
    for (index, peer) in chapters.iter().enumerate() {
        if index == idx || peer.source.stale {
            continue;
        }
        let term = blank(&compact(&peer.source.snippet, 145));
        if !term.is_empty() && !answers.contains(&term) && !source.contains(&term) {
            answers.push(term);
        }
        if answers.len() >= 3 {
            break;
        }
    }
    if answers.len() < 3 {
        let alternative = if zh {
            "原文未提及"
        } else {
            "Not in the source"
        }
        .to_string();
        if !answers.contains(&alternative) {
            answers.push(alternative)
        }
    }
    let correct = (fingerprint(&chapter.source).as_bytes()[0] as usize) % answers.len();
    answers.swap(0, correct);
    Some(Question {
        prompt,
        answers,
        correct,
    })
}
