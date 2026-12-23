use std::collections::HashMap;

use openlark_core::llm_wiki::{
    fingerprint_str, reverse_engineer_codebase, CodebaseFileInput, KgNodeKind, KgRelation,
    LlmWikiLintSeverity, LlmWikiPage, LlmWikiPageKind, ReverseCodebaseOptions,
};
use openlark_core::noema::NoemaMemoryState;

fn sample_codebase() -> Vec<CodebaseFileInput> {
    vec![
        CodebaseFileInput {
            rel_path: "README.md".to_string(),
            content: "# Acme Workspace\nPure-Rust + TypeScript collaborative platform.\n- Server handles JWT sessions and SQLite persistence.\n".to_string(),
        },
        CodebaseFileInput {
            rel_path: "crates/auth/Cargo.toml".to_string(),
            content: "[package]\nname = \"acme-auth\"\n[dependencies]\nserde = \"1\"\n".to_string(),
        },
        CodebaseFileInput {
            rel_path: "crates/auth/src/lib.rs".to_string(),
            content: "//! Authentication, JWT signing, and SQLite session store.\npub struct SessionToken {\n    pub user_id: u64,\n}\npub fn verify_jwt(token: &str) -> bool {\n    let _ = std::env::var(\"ACME_JWT_SECRET\");\n    !token.is_empty()\n}\npub const SCHEMA: &str = \"CREATE TABLE IF NOT EXISTS user_sessions (id INTEGER PRIMARY KEY)\";\n// CREATE TABLE commented_out (id INTEGER);\n// Do not embed key: sk-live-secret-999999999\n".to_string(),
        },
        CodebaseFileInput {
            rel_path: "crates/api/Cargo.toml".to_string(),
            content: "[package]\nname = \"acme-api\"\n[dependencies]\nacme-auth = { path = \"../auth\" }\n".to_string(),
        },
        CodebaseFileInput {
            rel_path: "crates/api/src/routes.rs".to_string(),
            content: "use acme_auth::verify_jwt;\npub fn build_routes() -> Router {\n    Router::new()\n        .route(\"/api/v1/sessions\", post(login))\n        .route(\"/api/v1/knowledge\", get(list_knowledge).put(save_knowledge))\n        // .route(\"/api/v1/retired\", get(retired))\n}\n".to_string(),
        },
        CodebaseFileInput {
            rel_path: "packages/web/src/client.ts".to_string(),
            content: "export async function fetchSession(token: string) {\n  return verifyAuth(token);\n}\nfunction verifyAuth(t: string) { return t.length > 0; }\n".to_string(),
        },
    ]
}

#[test]
fn reverse_engineer_codebase_builds_interlinked_wiki_and_respects_secret_gate() {
    let files = sample_codebase();
    let mut noema = NoemaMemoryState::default();
    let outcome = reverse_engineer_codebase(
        &files,
        ReverseCodebaseOptions {
            name: "Acme Knowledge".to_string(),
            repo_root: Some("/repo/acme".to_string()),
            now_label: "test".to_string(),
            auto_accept_memories: true,
        },
        &mut noema,
    );

    assert_eq!(outcome.files_analyzed, files.len());
    assert_eq!(outcome.modules_detected, 4); // root, auth, api, web
    assert!(outcome.symbols_extracted >= 3);
    assert_eq!(outcome.routes_detected, 2);
    assert!(outcome.secrets_rejected >= 1);
    assert!(outcome.memories_auto_accepted >= 2);

    let arch = outcome.wiki.find_page("architecture").expect("architecture page");
    assert!(arch.body_markdown.contains("flowchart LR"));
    assert!(arch.body_markdown.contains("api --> auth"));

    let apis = outcome.wiki.find_page("apis/surfaces").expect("apis page");
    assert!(apis.body_markdown.contains("/api/v1/sessions"));
    assert!(apis.body_markdown.contains("user_sessions"));
    assert!(apis.body_markdown.contains("ACME_JWT_SECRET"));
    assert!(apis.body_markdown.contains("`/api/v1/knowledge` (GET, PUT)"));
    assert!(!apis.body_markdown.contains("retired"), "commented-out routes are not surfaces");
    assert!(!apis.body_markdown.contains("commented_out"), "commented-out SQL is not a table");

    let index_md = outcome.wiki.render_index_md();
    assert!(index_md.contains("[[overview]]"));
    assert!(index_md.contains("[[architecture]]"));
    assert!(index_md.contains("[[modules/auth]]"));
    assert!(index_md.contains("[[modules/api]]"));

    let log_md = outcome.wiki.render_log_md();
    assert!(log_md.contains("reverse-codebase"));
    assert!(outcome.wiki.schema_markdown.contains("SCHEMA.md"));

    // Verify Knowledge Graph nodes, cross-module symbol references, ego-graph, shortest path, & exports
    assert!(outcome.graph_nodes >= 8);
    assert!(outcome.graph_edges >= 6);
    let kg = &outcome.wiki.knowledge_graph;
    assert!(kg.nodes.iter().any(|n| n.id == "mod:auth" && n.kind == KgNodeKind::Module));
    assert!(kg.nodes.iter().any(|n| n.id == "sym:auth:verify_jwt" && n.kind == KgNodeKind::Symbol));
    assert!(kg.nodes.iter().any(|n| n.id == "route:/api/v1/sessions" && n.kind == KgNodeKind::Route));
    assert!(kg.nodes.iter().any(|n| n.id == "table:user_sessions" && n.kind == KgNodeKind::Table));
    assert!(kg.nodes.iter().any(|n| n.id == "env:ACME_JWT_SECRET" && n.kind == KgNodeKind::EnvVar));
    assert!(kg
        .edges
        .iter()
        .any(|e| e.from == "mod:api" && e.to == "sym:auth:verify_jwt" && e.relation == KgRelation::References && e.weight == 1));

    let stats = kg.stats();
    assert_eq!(stats.total_nodes, kg.nodes.len());
    assert!(!stats.top_hubs.is_empty());

    let ego = kg.ego_graph("api", 2);
    assert!(ego.nodes.iter().any(|n| n.id == "mod:api"));
    assert!(ego.nodes.iter().any(|n| n.id == "mod:auth"));

    let path = kg.shortest_path("api", "auth").expect("path api -> auth");
    assert!(!path.is_empty());

    let mmd = kg.to_mermaid(50);
    assert!(mmd.contains("flowchart LR"));
    let dot = kg.to_dot(50);
    assert!(dot.contains("digraph CodeKnowledgeGraph"));
    let wb = kg.to_whiteboard(99, 50);
    assert!(!wb.nodes.is_empty());
    let svg = kg.to_svg(50);
    assert!(svg.contains("<svg"));
}

#[test]
fn llm_wiki_ingest_query_file_back_and_lint_catches_defects() {
    let files = sample_codebase();
    let mut noema = NoemaMemoryState::default();
    let mut wiki = reverse_engineer_codebase(
        &files,
        ReverseCodebaseOptions {
            name: "Acme Knowledge".to_string(),
            repo_root: None,
            now_label: "t0".to_string(),
            auto_accept_memories: true,
        },
        &mut noema,
    )
    .wiki;

    // 1. Ingest a new ADR source
    let adr = "# ADR-001: Keep acme-auth Stateless\nAll gateway routes in acme-api validate JWT tokens.\n";
    let ingested = wiki.ingest_source(
        "docs/adr-001.md",
        adr,
        Some("ADR-001 Auth"),
        &mut noema,
        "t1",
    );
    assert_eq!(ingested.slug, "sources/docs/adr-001");

    // 2. Query and file answer back into `qa/`
    let qres = wiki.query("acme-api sessions", &noema, true, "t2");
    assert!(qres.matched_pages.iter().any(|p| p == "modules/api" || p == "apis/surfaces"));
    let filed = qres.filed_page_slug.expect("qa page created");
    assert!(wiki.find_page(&filed).is_some());

    // 3. Lint when healthy vs broken/orphan/stale
    let mut current_fps: HashMap<String, String> = files
        .iter()
        .map(|f| (f.rel_path.clone(), fingerprint_str(&f.content)))
        .collect();
    current_fps.insert("docs/adr-001.md".to_string(), fingerprint_str(adr));

    let clean_report = wiki.lint(Some(&current_fps), Some(&noema), "t3");
    assert!(clean_report.healthy, "unexpected lint issues: {:?}", clean_report.issues);

    // Introduce defects: stale source, missing source, broken link, orphan page
    current_fps.insert(
        "crates/auth/src/lib.rs".to_string(),
        fingerprint_str("modified content"),
    );
    current_fps.remove("crates/api/Cargo.toml");
    wiki.upsert_page(LlmWikiPage {
        slug: "notes/orphan".to_string(),
        title: "Orphan Note".to_string(),
        kind: LlmWikiPageKind::Decision,
        summary: "Unlinked note with broken link.".to_string(),
        body_markdown: "Links to [[missing/nonexistent-page]].".to_string(),
        links: Vec::new(),
        tags: vec!["test".to_string()],
        sources: Vec::new(),
        updated_at: "t4".to_string(),
    });

    let dirty = wiki.lint(Some(&current_fps), Some(&noema), "t5");
    assert!(!dirty.healthy);
    assert_eq!(dirty.broken_links, 1);
    assert_eq!(dirty.orphan_pages, 1);
    assert_eq!(dirty.stale_sources, 2);
    assert!(dirty
        .issues
        .iter()
        .any(|i| i.severity == LlmWikiLintSeverity::Error && i.code == "broken_wikilink"));
}
