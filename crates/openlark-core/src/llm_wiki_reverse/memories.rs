//! Durable Noema memories distilled from a scan, plus the credential audit.

use std::collections::BTreeMap;
use std::sync::OnceLock;

use regex::Regex;

use super::Ctx;
use crate::code_analysis::project::SourceFile;
use crate::code_analysis::{is_code_language, is_test_path, ModuleFacts};
use crate::noema::{
    contains_secret_material, contains_secret_token, review_decide, submit_candidate,
    NoemaMemoryKind, NoemaMemoryState, NoemaRememberRequest, NoemaReviewAction, NoemaScope,
    NoemaSensitivity, NoemaSubmitOutcome,
};

#[derive(Default)]
pub(super) struct MemoryCounts {
    pub queued: usize,
    pub accepted: usize,
    pub rejected: usize,
}

/// Source code names passwords constantly; only a literal value is a leak, and in test code
/// only a value in a real credential format is.
fn leaks_secret(lang: &str, in_test: bool, line: &str) -> bool {
    static LITERAL: OnceLock<Regex> = OnceLock::new();
    if !is_code_language(lang) {
        return contains_secret_material(line);
    }
    contains_secret_token(line)
        || line.contains("PRIVATE KEY-----")
        || !in_test && LITERAL
            .get_or_init(|| {
                Regex::new(r#"(?i)\b(?:api_?key|secret_key|access_token|password|passwd)["']?\s*[:=]\s*["'][^"'\s{}$<>]{8,}["']"#)
                    .expect("valid literal secret pattern")
            })
            .is_match(line)
}

pub(super) fn distill(
    ctx: &Ctx,
    inputs: &[SourceFile],
    accept: bool,
    noema: &mut NoemaMemoryState,
) -> MemoryCounts {
    let request = |text: String,
                   kind,
                   tags: Vec<String>,
                   entity: Vec<String>,
                   source: String,
                   confidence,
                   importance| {
        NoemaRememberRequest {
            text,
            scope: NoemaScope::Project,
            kind,
            sensitivity: NoemaSensitivity::Internal,
            tags,
            entities: entity,
            source_doc_id: None,
            source_doc_title: Some(source),
            wiki_space_id: None,
            confidence,
            importance,
        }
    };
    let mut requests = vec![request(
        format!(
            "Codebase `{}` comprises {} modules ({} files, {} lines) with languages [{}].",
            ctx.title,
            ctx.modules.len(),
            ctx.files,
            ctx.lines,
            ctx.languages
        ),
        NoemaMemoryKind::Fact,
        vec!["codebase".to_string(), "architecture".to_string()],
        vec![ctx.title.clone()],
        "overview".to_string(),
        0.94,
        0.85,
    )];

    // The most connected modules carry the durable facts, not the alphabetically first ones.
    let mut dependents: BTreeMap<&str, usize> = BTreeMap::new();
    for m in ctx.modules.values() {
        for d in m.deps.keys() {
            *dependents.entry(d).or_insert(0) += 1;
        }
    }
    let mut ranked: Vec<&ModuleFacts> = ctx.modules.values().collect();
    ranked.sort_by_key(|m| {
        let degree = m.deps.len() + dependents.get(m.slug.as_str()).copied().unwrap_or(0);
        (
            std::cmp::Reverse(degree),
            std::cmp::Reverse(ctx.lines_of(&m.slug)),
            m.slug.clone(),
        )
    });
    for m in ranked.into_iter().take(16) {
        let mut text = format!(
            "Module `{}` (`{}`) has {} source files ({} lines)",
            m.title,
            m.prefix,
            m.files.len(),
            ctx.lines_of(&m.slug)
        );
        if !m.deps.is_empty() {
            let deps: Vec<&str> = m.deps.keys().map(String::as_str).collect();
            text.push_str(&format!(" and depends on [{}]", deps.join(", ")));
        }
        if !m.routes.is_empty() {
            let sample: Vec<&str> = m
                .routes
                .iter()
                .take(3)
                .map(|r| r.item.path.as_str())
                .collect();
            text.push_str(&format!(
                "; exposes {} HTTP routes (e.g. {})",
                m.routes.len(),
                sample.join(", ")
            ));
        }
        text.push('.');
        requests.push(request(
            text,
            NoemaMemoryKind::Decision,
            vec!["module".to_string(), m.slug.clone()],
            vec![m.title.clone()],
            format!("modules/{}", m.slug),
            0.90,
            0.78,
        ));
    }

    // Suspicious lines go through the Noema secret gate, so credentials are blocked and audited.
    for f in inputs {
        let in_test = is_test_path(&f.path);
        let leak = f.content.lines().map(str::trim).find(|t| {
            t.len() > 8
                && t.len() <= 220
                && leaks_secret(f.lang, in_test, t)
                && contains_secret_material(t)
        });
        if let Some(line) = leak {
            let mut req = request(
                line.to_string(),
                NoemaMemoryKind::Constraint,
                vec!["secret-scan".to_string()],
                Vec::new(),
                f.path.clone(),
                1.0,
                0.9,
            );
            req.sensitivity = NoemaSensitivity::Secret;
            requests.push(req);
        }
    }

    let mut counts = MemoryCounts::default();
    for req in requests {
        match submit_candidate(noema, req, "llm-wiki-reverse", &ctx.now) {
            NoemaSubmitOutcome::Queued { candidate_id } => {
                let accepted = accept
                    && review_decide(
                        noema,
                        &candidate_id,
                        NoemaReviewAction::Accept,
                        "llm-wiki-reverse",
                        &ctx.now,
                    )
                    .is_ok();
                if accepted {
                    counts.accepted += 1;
                } else {
                    counts.queued += 1;
                }
            }
            NoemaSubmitOutcome::AutoAccepted { .. } => counts.accepted += 1,
            NoemaSubmitOutcome::RejectedSecret => counts.rejected += 1,
            NoemaSubmitOutcome::DuplicatePending { .. }
            | NoemaSubmitOutcome::PolicyDenied { .. } => {}
        }
    }
    counts
}
