//! Markdown pages compiled from the module facts.

use std::collections::BTreeMap;

use super::{concept_title, methods, module_link, Ctx, GRAPH, SURFACES};
use crate::code_analysis::project::Located;
use crate::code_analysis::{is_code_language, ModuleFacts, Named};
use crate::llm_wiki::{CodeKnowledgeGraph, LlmWikiPage, LlmWikiPageKind, LlmWikiSourceRef};

pub(super) fn surfaces_page(ctx: &Ctx) -> LlmWikiPage {
    let mut body = String::from("# APIs, CLI & Persistence Surfaces\n\nCross-module runtime interfaces read from source code. Test code is excluded.\n\n");
    let mut section = |title: &str, limit: usize, items: Vec<String>| {
        if items.is_empty() {
            return;
        }
        body.push_str(&format!("## {title}\n\n"));
        for line in items.iter().take(limit) {
            body.push_str(line);
            body.push('\n');
        }
        if items.len() > limit {
            body.push_str(&format!("- … and {} more\n", items.len() - limit));
        }
        body.push('\n');
    };
    let named = |pick: fn(&ModuleFacts) -> &Vec<Located<Named>>| -> Vec<String> {
        ctx.modules
            .values()
            .flat_map(|m| pick(m).iter().map(move |n| (m, n)))
            .map(|(m, n)| {
                format!(
                    "- `{}` — {} (`{}:{}`)",
                    n.item.name,
                    module_link(&m.slug),
                    n.path,
                    n.item.line
                )
            })
            .collect()
    };
    let routes = ctx
        .modules
        .values()
        .flat_map(|m| m.routes.iter().map(move |r| (m, r)))
        .map(|(m, r)| {
            let verbs = methods(&r.item);
            let verbs = if verbs.is_empty() {
                verbs
            } else {
                format!(" ({verbs})")
            };
            format!(
                "- `{}`{verbs} — {} (`{}:{}`)",
                r.item.path,
                module_link(&m.slug),
                r.path,
                r.item.line
            )
        })
        .collect();
    section("HTTP / REST Routes", 400, routes);
    section("CLI Subcommands", 300, named(|m| &m.cli_commands));
    section("MCP Tools", 200, named(|m| &m.mcp_tools));
    section("Database Tables", 200, named(|m| &m.tables));
    section("Environment Variables", 200, named(|m| &m.env_vars));

    let count = |f: fn(&ModuleFacts) -> usize| ctx.modules.values().map(f).sum::<usize>();
    let mut page = ctx.page(
        SURFACES,
        "APIs, CLI & Data Surfaces".to_string(),
        LlmWikiPageKind::Api,
        format!(
            "{} HTTP routes, {} CLI commands, {} MCP tools, {} SQL tables.",
            count(|m| m.routes.len()),
            count(|m| m.cli_commands.len()),
            count(|m| m.mcp_tools.len()),
            count(|m| m.tables.len())
        ),
    );
    page.body_markdown = body;
    page.links = vec!["overview".to_string(), "architecture".to_string()];
    page.tags = ["api", "cli", "mcp"].map(str::to_string).to_vec();
    page
}

pub(super) fn concept_page(ctx: &Ctx, concept: &str, modules: &[String]) -> LlmWikiPage {
    let title = concept_title(concept);
    let mut body = format!(
        "# Concept: {title}\n\nCross-cutting concern spanning {} module(s).\n\n## Participating Modules\n\n",
        modules.len()
    );
    for slug in modules {
        body.push_str(&format!(
            "- {} — {}\n",
            module_link(slug),
            ctx.modules[slug].concepts[concept]
        ));
    }
    let mut page = ctx.page(
        &format!("concepts/{concept}"),
        title,
        LlmWikiPageKind::Concept,
        format!(
            "Cross-module concern shared across {} module(s).",
            modules.len()
        ),
    );
    page.body_markdown = body;
    page.links = vec!["architecture".to_string()];
    page.tags = vec!["concept".to_string(), concept.to_string()];
    page
}

pub(super) fn primary_language(sources: &[LlmWikiSourceRef]) -> String {
    let mut by_lines: BTreeMap<&str, usize> = BTreeMap::new();
    let any_code = sources.iter().any(|s| is_code_language(&s.language));
    for s in sources {
        if !any_code || is_code_language(&s.language) {
            *by_lines.entry(&s.language).or_insert(0) += s.line_count.max(1);
        }
    }
    by_lines
        .into_iter()
        .max_by_key(|(_, n)| *n)
        .map(|(l, _)| l.to_string())
        .unwrap_or_else(|| "Mixed".to_string())
}

pub(super) fn module_page(ctx: &Ctx, m: &ModuleFacts) -> LlmWikiPage {
    let sources = &ctx.sources[&m.slug];
    let lines = ctx.lines_of(&m.slug);
    let lang = primary_language(sources);
    let mut body = format!(
        "# Module: `{}`\n\n- **Directory**: `{}`\n- **Primary Language**: {lang} ({} files, {lines} lines)\n",
        m.title,
        m.prefix,
        sources.len()
    );
    if let Some(pkg) = &m.package {
        body.push_str(&format!("- **Package / Crate**: `{pkg}`\n"));
    }
    if m.description.is_some() || !m.docs.is_empty() {
        body.push_str("\n## Module Purpose & Doc Hints\n\n");
        if let Some(d) = &m.description {
            body.push_str(&format!("- {d}\n"));
        }
        for (path, doc) in &m.docs {
            body.push_str(&format!("- `{path}`: {doc}\n"));
        }
    }
    if !m.deps.is_empty() {
        body.push_str("\n## Internal Dependencies\n\n");
        for (dep, files) in &m.deps {
            let usage = match files {
                0 => "declared, no direct import found".to_string(),
                n => format!("imported by {n} file(s)"),
            };
            body.push_str(&format!("- {} — {usage}\n", module_link(dep)));
        }
    }
    let dev_only: Vec<&String> = m
        .dev_deps
        .iter()
        .filter(|d| !m.deps.contains_key(*d))
        .collect();
    if !dev_only.is_empty() {
        body.push_str("\n## Test-only Dependencies\n\n");
        for dep in dev_only {
            body.push_str(&format!("- {}\n", module_link(dep)));
        }
    }
    let concepts: Vec<_> = m
        .concepts
        .iter()
        .filter(|(c, _)| ctx.concepts.contains_key(*c))
        .collect();
    if !concepts.is_empty() {
        body.push_str("\n## Cross-Cutting Concepts\n\n");
        for (c, why) in concepts {
            body.push_str(&format!("- [[concepts/{c}]] — {why}\n"));
        }
    }
    if !m.symbols.is_empty() {
        body.push_str("\n## Public API & Key Symbols\n\n");
        const LIMIT: usize = 48;
        for s in m.symbols.iter().take(LIMIT) {
            let used = match s.used_by.len() {
                0 => String::new(),
                n => format!(" — used by {n} module(s)"),
            };
            body.push_str(&format!(
                "- {} `{}` (`{}:{}`){used}\n",
                s.kind, s.name, s.path, s.line
            ));
        }
        if m.symbols.len() > LIMIT {
            body.push_str(&format!("- … and {} more\n", m.symbols.len() - LIMIT));
        }
    }
    if !m.routes.is_empty() || !m.cli_commands.is_empty() || !m.mcp_tools.is_empty() {
        body.push_str(
            "\n## Exposed Surfaces\n\nSee [[apis/surfaces]] for full cross-repo catalog:\n\n",
        );
        for r in m.routes.iter().take(20) {
            body.push_str(&format!(
                "- Route: `{}` {}\n",
                r.item.path,
                methods(&r.item)
            ));
        }
        for c in m.cli_commands.iter().take(20) {
            body.push_str(&format!("- CLI: `{}`\n", c.item.name));
        }
        for t in m.mcp_tools.iter().take(20) {
            body.push_str(&format!("- MCP: `{}`\n", t.item.name));
        }
    }
    body.push_str("\n## Source Inventory\n\n");
    for s in sources {
        body.push_str(&format!(
            "- `{}` ({}, {} lines)\n",
            s.path, s.language, s.line_count
        ));
    }

    let mut page = ctx.page(
        &format!("modules/{}", m.slug),
        format!("Module: {}", m.title),
        LlmWikiPageKind::Module,
        format!(
            "{} files ({lang}, {lines} lines), {} symbols, {} deps.",
            sources.len(),
            m.symbols.len(),
            m.deps.len()
        ),
    );
    page.body_markdown = body;
    page.links = vec!["overview".to_string(), "architecture".to_string()];
    page.tags = vec![
        "module".to_string(),
        lang.to_ascii_lowercase(),
        m.slug.clone(),
    ];
    page.sources = sources.clone();
    page
}

pub(super) fn architecture_page(ctx: &Ctx) -> LlmWikiPage {
    let id = |slug: &str| slug.replace(['-', '/', '.'], "_");
    let mut body = format!(
        "# {} — Architecture\n\nGenerated structural map across {} module(s).\n\n## Module Dependency Graph\n\n```mermaid\nflowchart LR\n",
        ctx.title,
        ctx.modules.len()
    );
    for m in ctx.modules.values() {
        body.push_str(&format!("  {}[\"{}\"]\n", id(&m.slug), m.title));
        for dep in m.deps.keys() {
            body.push_str(&format!("  {} --> {}\n", id(&m.slug), id(dep)));
        }
    }
    if ctx.modules.len() > 1 && ctx.modules.values().all(|m| m.deps.is_empty()) {
        body.push_str("  %% No inter-module imports detected\n");
    }
    body.push_str("```\n\n## Module Breakdown\n\n");
    for m in ctx.modules.values() {
        let deps: Vec<String> = m.deps.keys().map(|d| module_link(d)).collect();
        body.push_str(&format!(
            "- {} — {} files, {} symbols, deps: [{}]\n",
            module_link(&m.slug),
            m.files.len(),
            m.symbols.len(),
            deps.join(", ")
        ));
    }
    if !ctx.concepts.is_empty() {
        body.push_str("\n## Cross-Cutting Architectural Concerns\n\n");
        for c in ctx.concepts.keys() {
            body.push_str(&format!("- [[concepts/{c}]]\n"));
        }
    }
    if ctx.has_surfaces {
        body.push_str("\n## Runtime Surfaces\n\n- [[apis/surfaces]]\n");
    }
    body.push_str("\n## Knowledge Graph\n\n- [[graph/knowledge-graph]] — Full entity-relation graph across modules, symbols, routes, tables & concepts\n");
    let mut page = ctx.page(
        "architecture",
        format!("{} Architecture", ctx.title),
        LlmWikiPageKind::Architecture,
        format!(
            "Dependency graph and structural breakdown across {} modules.",
            ctx.modules.len()
        ),
    );
    page.body_markdown = body;
    page.links = vec!["overview".to_string()];
    page.tags = vec!["architecture".to_string(), "mermaid".to_string()];
    page
}

pub(super) fn overview_page(ctx: &Ctx) -> LlmWikiPage {
    let symbols: usize = ctx.modules.values().map(|m| m.symbols.len()).sum();
    let routes: usize = ctx.modules.values().map(|m| m.routes.len()).sum();
    let mut body = format!(
        "# {} — Overview\n\n{}\n\n## Repository Snapshot\n\n- **Files analyzed**: {} ({} lines)\n- **Languages**: {}\n- **Modules**: {} · **Extracted public symbols**: {symbols} · **HTTP routes**: {routes}\n- **Container build**: {}\n\n## Core Navigation\n\n- [[architecture]] — Crate/module dependency graph & invariants\n- [[graph/knowledge-graph]] — Entity-relation Knowledge Graph (modules, symbols, routes, tables, concepts)\n",
        ctx.title,
        ctx.description,
        ctx.files,
        ctx.lines,
        ctx.languages,
        ctx.modules.len(),
        if ctx.meta.has_dockerfile { "Dockerfile detected" } else { "No root Dockerfile" }
    );
    if ctx.has_surfaces {
        body.push_str("- [[apis/surfaces]] — HTTP endpoints, CLI commands, MCP tools, DB tables & env config\n");
    }
    let mut list = |title: &str, items: Vec<String>| {
        if !items.is_empty() {
            body.push_str(&format!("\n## {title}\n\n"));
            for i in items {
                body.push_str(&format!("- {i}\n"));
            }
        }
    };
    list(
        "Declared Dependencies Sample",
        ctx.meta
            .stack_deps
            .iter()
            .map(|d| format!("`{d}`"))
            .collect(),
    );
    list("Key README Highlights", ctx.meta.readme_bullets.clone());
    list(
        "Modules",
        ctx.modules
            .values()
            .map(|m| {
                format!(
                    "{} — {} files, {} lines, {} symbols",
                    module_link(&m.slug),
                    m.files.len(),
                    ctx.lines_of(&m.slug),
                    m.symbols.len()
                )
            })
            .collect(),
    );
    list(
        "Concepts",
        ctx.concepts
            .keys()
            .map(|c| format!("[[concepts/{c}]]"))
            .collect(),
    );

    let mut page = ctx.page(
        "overview",
        format!("{} Overview", ctx.title),
        LlmWikiPageKind::Overview,
        format!(
            "High-level knowledge map of {} ({} files, {} modules).",
            ctx.title,
            ctx.files,
            ctx.modules.len()
        ),
    );
    page.body_markdown = body;
    page.tags = vec!["overview".to_string()];
    page
}

pub(super) fn graph_page(ctx: &Ctx, graph: &CodeKnowledgeGraph) -> LlmWikiPage {
    let stats = graph.stats();
    let mut body = format!(
        "# {} — Code Knowledge Graph\n\nStructured entity-relation graph extracted from {} files ({} nodes, {} edges).\n\n## Top Architectural Hubs\n\n",
        ctx.title, ctx.files, stats.total_nodes, stats.total_edges
    );
    for h in &stats.top_hubs {
        body.push_str(&format!(
            "- **{}** (`{}`, `{}`) — degree {} (in: {}, out: {})\n",
            h.label,
            h.kind.as_str(),
            h.id,
            h.degree,
            h.in_degree,
            h.out_degree
        ));
    }
    body.push_str("\n## Clustered Entity-Relation Diagram\n\n```mermaid\n");
    body.push_str(&graph.to_mermaid(60));
    body.push_str("```\n");
    let mut page = ctx.page(
        GRAPH,
        format!("{} Knowledge Graph", ctx.title),
        LlmWikiPageKind::Architecture,
        format!(
            "Code Knowledge Graph: {} entities and {} relations across modules, symbols, and surfaces.",
            stats.total_nodes, stats.total_edges
        ),
    );
    page.body_markdown = body;
    page.links = ["overview", "architecture"].map(str::to_string).to_vec();
    page.links
        .extend(ctx.modules.keys().map(|s| format!("modules/{s}")));
    page.tags = vec!["knowledge-graph".to_string(), "mermaid".to_string()];
    page
}
