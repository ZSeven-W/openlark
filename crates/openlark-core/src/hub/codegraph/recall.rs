//! Graph projection over a server-authorized set of notebook passages.
//! This code has no access to a repository, snapshot, private local history
//! or credentials. Return the original references for revalidation.
use super::Evidence;
use regex::Regex;
use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::sync::OnceLock;

fn keys(text: &str) -> BTreeSet<String> {
    static IDENT: OnceLock<Regex> = OnceLock::new();
    let pattern = IDENT.get_or_init(|| Regex::new(
        r"\[\[([^\]\r\n#|]{1,100})(?:[#|][^\]\r\n]*)?\]\]|`([A-Za-z0-9_$./:-]{2,100})`|\b(?:fn|class|struct|enum|trait|interface|function|impl|type|const|table)\s+([A-Za-z0-9_$]{2,100})|\b([A-Za-z_$][A-Za-z0-9_$.:-]{1,99})\s*\(|\b([A-Za-z][A-Za-z0-9]*_[A-Za-z0-9_]{1,95})\b"
    ).expect("reference expression"));
    pattern
        .captures_iter(text)
        .take(80)
        .filter_map(|c| {
            c.iter()
                .skip(1)
                .flatten()
                .next()
                .map(|m| m.as_str().trim().to_lowercase())
        })
        .filter(|s| {
            !s.is_empty()
                && !matches!(
                    s.as_str(),
                    "if" | "while"
                        | "for"
                        | "match"
                        | "function"
                        | "fn"
                        | "switch"
                        | "expect"
                        | "unwrap"
                        | "return"
                        | "assert"
                        | "println"
                        | "format"
                        | "new"
                        | "some"
                        | "none"
                )
        })
        .collect()
}

/// Allow one small, local expansion through explicit source links only.
/// Callers must run the follow-up queries in the same filtered notebook.
pub fn query_terms(rows: &[Evidence]) -> Vec<String> {
    let mut terms = Vec::new();
    for row in rows
        .iter()
        .filter(|e| !e.stale && !e.id.is_empty())
        .take(12)
    {
        for key in keys(&row.snippet) {
            if key.len() > 96
                || key.len() < 2
                || key.chars().any(char::is_control)
                || key.contains("://")
                || key.contains("..")
                || key.starts_with('/')
                || ["ol_pat_", "ola_", "sk-", "secret", "token="]
                    .iter()
                    .any(|p| key.starts_with(p))
                || key == row.title.to_lowercase()
                || terms.contains(&key)
            {
                continue;
            }
            terms.push(key);
            if terms.len() == 3 {
                return terms;
            }
        }
    }
    terms
}

/// Project a bounded local neighborhood from fresh evidence only. Query terms
/// select roots. Prefer explicit links to same-name references. Never infer
/// edges through stale or absent items; cross-document matches remain hints.
pub fn query_graph(evidence: &[Evidence], query: &str, limit: usize) -> Vec<Evidence> {
    if query.trim().is_empty() || limit == 0 || query.len() > 4096 {
        return Vec::new();
    }
    let mut seen = BTreeSet::new();
    let rows: Vec<_> = evidence
        .iter()
        .filter(|e| {
            !e.stale
                && !e.id.is_empty()
                && !e.snippet.is_empty()
                && !e.revision.is_empty()
                && !e.locator.is_empty()
                && seen.insert((&e.id, &e.revision))
        })
        .take(256)
        .collect();
    let mut index = BTreeMap::<String, Vec<usize>>::new();
    let mut links = Vec::new();
    let q = query.trim().to_lowercase();
    let terms = q
        .split(|c: char| !c.is_alphanumeric() && c != '_')
        .filter(|s| s.len() >= 3)
        .take(24)
        .collect::<Vec<_>>();
    let mut seeds = Vec::new();
    for (idx, e) in rows.iter().enumerate() {
        let mut named = keys(&e.snippet);
        let title = e.title.trim().to_lowercase();
        if !title.is_empty() {
            named.insert(title);
        }
        for key in &named {
            index.entry(key.clone()).or_default().push(idx)
        }
        links.push(named);
        let body = format!("{} {} {}", e.title, e.locator, e.snippet).to_lowercase();
        if body.contains(&q) || terms.iter().any(|t| body.contains(*t)) {
            seeds.push(idx)
        }
    }
    // Sources may be selected semantically by the upstream notebook query.
    if seeds.is_empty() {
        seeds.extend((0..rows.len()).take(1));
    }
    let mut depth = vec![usize::MAX; rows.len()];
    let mut queue = VecDeque::new();
    for i in seeds {
        depth[i] = 0;
        queue.push_back(i);
    }
    while let Some(i) = queue.pop_front() {
        if depth[i] >= 2 {
            continue;
        }
        for name in &links[i] {
            for &j in &index[name] {
                if depth[j] != usize::MAX {
                    continue;
                }
                depth[j] = depth[i] + 1;
                queue.push_back(j);
            }
        }
    }
    let mut out = Vec::new();
    for (i, e) in rows.into_iter().enumerate() {
        if depth[i] == usize::MAX {
            continue;
        }
        let mut item = e.clone();
        let link = links[i]
            .iter()
            .find(|k| index[*k].iter().any(|&j| j != i && depth[j] <= depth[i]));
        let role = match depth[i] {
            0 => "Source",
            1 => "Direct reference",
            _ => "Indirect reference",
        };
        item.reason = match link {
            Some(word) => format!("{role} · {word} · verify association"),
            None => role.to_owned(),
        };
        item.score = item.score.saturating_add(match depth[i] {
            0 => 50,
            1 => 30,
            _ => 10,
        });
        out.push((depth[i], item));
    }
    out.sort_by(|(ia, a), (ib, b)| {
        ia.cmp(ib)
            .then_with(|| b.score.cmp(&a.score))
            .then_with(|| a.id.cmp(&b.id))
    });
    out.into_iter()
        .take(limit.min(64))
        .map(|(_, v)| v)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn evidence_only_traversal_cannot_bridge_a_removed_passage() {
        let row = |id: u64, title: &str, s: &str| Evidence {
            doc_id: id,
            id: format!("nb-{id}"),
            title: title.into(),
            snippet: s.into(),
            locator: format!("line:{id}"),
            revision: "v1".into(),
            ..Default::default()
        };
        let mut rows = [
            row(1, "Price", "[[Rule]]"),
            row(2, "Rule", "`calculate_fee`"),
            row(3, "Engine", "fn calculate_fee() {}"),
            row(4, "Elsewhere", "other"),
        ];
        assert_eq!(query_terms(&rows), vec!["rule", "calculate_fee"]);
        let selected = query_graph(&rows, "Price", 6);
        assert_eq!(
            selected.iter().map(|e| e.doc_id).collect::<Vec<_>>(),
            vec![1, 2, 3]
        );
        assert_eq!(selected[2].snippet, rows[2].snippet);
        rows[1].stale = true;
        assert_eq!(query_graph(&rows, "Price", 6).len(), 1);
        assert!(query_graph(&rows, "Price", 0).is_empty());
    }
}
