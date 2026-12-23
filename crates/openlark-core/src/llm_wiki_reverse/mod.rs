//! Compiles a repository into an [`LlmWiki`] and its Code Knowledge Graph from the facts
//! produced by [`crate::code_analysis`].

mod graph;
mod memories;
mod pages;

use std::collections::BTreeMap;

use crate::code_analysis::project::SourceFile;
use crate::code_analysis::{analyze_project, parse_cargo, parse_package_json, ModuleFacts, Route};
use crate::llm_wiki::{
    fingerprint_str, infer_language, CodebaseFileInput, LlmWiki, LlmWikiPage, LlmWikiPageKind,
    LlmWikiSourceRef, ReverseCodebaseOptions, ReverseCodebaseOutcome,
};
use crate::noema::{contains_secret_material, NoemaMemoryState};
use graph::build_graph;
use memories::distill;
use pages::{
    architecture_page, concept_page, graph_page, module_page, overview_page, surfaces_page,
};

const SURFACES: &str = "apis/surfaces";
const GRAPH: &str = "graph/knowledge-graph";

#[derive(Debug, Default)]
struct RootMetadata {
    project_name: Option<String>,
    description: Option<String>,
    readme_bullets: Vec<String>,
    stack_deps: Vec<String>,
    has_dockerfile: bool,
}

impl RootMetadata {
    fn read(files: &[SourceFile]) -> Self {
        let mut meta = Self::default();
        // The README is the best description of a project, whatever order files arrive in.
        for f in files
            .iter()
            .filter(|f| f.path.eq_ignore_ascii_case("README.md"))
        {
            meta.readme(f.content);
        }
        for f in files {
            let (name, description, deps) = match f.path.as_str() {
                "Cargo.toml" => {
                    let c = parse_cargo(f.content);
                    (c.name, c.description, c.deps)
                }
                "package.json" => {
                    let p = parse_package_json(f.content);
                    (p.name, p.description, p.deps)
                }
                p => {
                    meta.has_dockerfile |= p.ends_with("Dockerfile");
                    continue;
                }
            };
            meta.project_name = meta.project_name.take().or(name);
            meta.description = meta.description.take().or(description);
            for d in deps {
                if meta.stack_deps.len() < 16 && !meta.stack_deps.contains(&d) {
                    meta.stack_deps.push(d);
                }
            }
        }
        meta
    }

    fn readme(&mut self, content: &str) {
        for raw in content.lines() {
            let line = raw.trim();
            if let Some(h1) = line.strip_prefix("# ") {
                self.project_name
                    .get_or_insert_with(|| h1.trim().to_string());
            } else if (line.starts_with("- ") || line.starts_with("* "))
                && self.readme_bullets.len() < 8
                && line.len() > 14
                && !contains_secret_material(line)
            {
                self.readme_bullets
                    .push(line.trim_start_matches(['-', '*', ' ']).to_string());
            } else if self.description.is_none()
                && line.len() > 20
                && !line.starts_with(['#', '[', '<', '|', '>', '-', '*'])
                && !line.starts_with("![")
                && !line.starts_with("```")
            {
                self.description = Some(line.to_string());
            }
        }
    }
}

/// Everything the page builders share.
struct Ctx {
    title: String,
    description: String,
    now: String,
    modules: BTreeMap<String, ModuleFacts>,
    sources: BTreeMap<String, Vec<LlmWikiSourceRef>>,
    /// Concepts implemented by at least two modules (or any, in a single-module project).
    concepts: BTreeMap<String, Vec<String>>,
    has_surfaces: bool,
    files: usize,
    lines: usize,
    languages: String,
    meta: RootMetadata,
}

impl Ctx {
    fn lines_of(&self, slug: &str) -> usize {
        self.sources[slug].iter().map(|s| s.line_count).sum()
    }

    fn page(
        &self,
        slug: &str,
        title: String,
        kind: LlmWikiPageKind,
        summary: String,
    ) -> LlmWikiPage {
        LlmWikiPage {
            slug: slug.to_string(),
            title,
            kind,
            summary,
            body_markdown: String::new(),
            links: Vec::new(),
            tags: Vec::new(),
            sources: Vec::new(),
            updated_at: self.now.clone(),
        }
    }
}

fn module_link(slug: &str) -> String {
    format!("[[modules/{slug}]]")
}

fn concept_title(concept: &str) -> String {
    concept
        .split('-')
        .map(|w| {
            let mut ch = w.chars();
            ch.next()
                .map(|c| format!("{}{}", c.to_ascii_uppercase(), ch.as_str()))
                .unwrap_or_default()
        })
        .collect::<Vec<_>>()
        .join(" ")
}

fn methods(route: &Route) -> String {
    route.methods.iter().cloned().collect::<Vec<_>>().join(", ")
}

/// Compile a local repository's source files into a complete three-layer [`LlmWiki`]
/// (`overview`, `architecture`, `apis/surfaces`, `modules/*`, `concepts/*`, `index.md`,
/// `SCHEMA.md`, `log.md`) and distill key facts/decisions into [`NoemaMemoryState`].
pub fn reverse_engineer_codebase(
    files: &[CodebaseFileInput],
    opts: ReverseCodebaseOptions,
    noema: &mut NoemaMemoryState,
) -> ReverseCodebaseOutcome {
    let mut inputs: Vec<SourceFile> = files
        .iter()
        .map(|f| {
            let path = f.rel_path.trim_start_matches("./").replace('\\', "/");
            SourceFile {
                lang: infer_language(&path),
                path,
                content: &f.content,
            }
        })
        .filter(|f| !f.path.is_empty())
        .collect();
    inputs.sort_by(|a, b| a.path.cmp(&b.path));

    let facts = analyze_project(&inputs);
    let meta = RootMetadata::read(&inputs);
    let mut sources: BTreeMap<String, Vec<LlmWikiSourceRef>> = facts
        .modules
        .keys()
        .map(|k| (k.clone(), Vec::new()))
        .collect();
    let mut language_counts: BTreeMap<&str, usize> = BTreeMap::new();
    let mut lines = 0;
    for (f, slug) in inputs.iter().zip(&facts.file_module) {
        *language_counts.entry(f.lang).or_insert(0) += 1;
        let line_count = f.content.lines().count();
        lines += line_count;
        sources
            .get_mut(slug)
            .expect("known module")
            .push(LlmWikiSourceRef {
                path: f.path.clone(),
                fingerprint: fingerprint_str(f.content),
                language: f.lang.to_string(),
                line_count,
                ingested_at: opts.now_label.clone(),
            });
    }
    let mut concepts: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for m in facts.modules.values() {
        for c in m.concepts.keys() {
            concepts.entry(c.clone()).or_default().push(m.slug.clone());
        }
    }
    concepts.retain(|_, mods| mods.len() >= 2 || facts.modules.len() <= 1);

    let title = Some(opts.name.trim().to_string())
        .filter(|n| !n.is_empty())
        .or_else(|| meta.project_name.clone())
        .unwrap_or_else(|| "Codebase Knowledge Wiki".to_string());
    let ctx = Ctx {
        description: meta.description.clone().unwrap_or_else(|| {
            format!(
                "Reverse-engineered LLM-Wiki covering {} source files and {} modules.",
                inputs.len(),
                facts.modules.len()
            )
        }),
        title,
        now: opts.now_label.clone(),
        has_surfaces: facts.modules.values().any(|m| {
            !(m.routes.is_empty()
                && m.mcp_tools.is_empty()
                && m.cli_commands.is_empty()
                && m.tables.is_empty()
                && m.env_vars.is_empty())
        }),
        modules: facts.modules,
        sources,
        concepts,
        files: inputs.len(),
        lines,
        languages: language_counts
            .iter()
            .map(|(l, n)| format!("{l}: {n}"))
            .collect::<Vec<_>>()
            .join(", "),
        meta,
    };

    let mut wiki = LlmWiki::new(
        ctx.title.clone(),
        ctx.description.clone(),
        opts.repo_root.clone(),
    );
    for src in ctx.sources.values().flatten() {
        wiki.upsert_source_ref(src.clone());
    }
    if ctx.has_surfaces {
        wiki.upsert_page(surfaces_page(&ctx));
    }
    for (concept, modules) in &ctx.concepts {
        wiki.upsert_page(concept_page(&ctx, concept, modules));
    }
    for m in ctx.modules.values() {
        wiki.upsert_page(module_page(&ctx, m));
    }
    wiki.upsert_page(architecture_page(&ctx));
    wiki.upsert_page(overview_page(&ctx));

    let memories = distill(&ctx, &inputs, opts.auto_accept_memories, noema);

    let graph = build_graph(&ctx, opts.repo_root);
    wiki.upsert_page(graph_page(&ctx, &graph));
    let (graph_nodes, graph_edges) = (graph.nodes.len(), graph.edges.len());
    wiki.knowledge_graph = graph;

    let page_list: Vec<String> = wiki.pages.iter().map(|p| p.slug.clone()).collect();
    wiki.append_log(
        "reverse-codebase",
        format!(
            "Reverse-engineered {} files into {} modules, {} wiki pages & Knowledge Graph ({graph_nodes} nodes, {graph_edges} edges) (queued={}, auto={}, secrets_rejected={})",
            ctx.files,
            ctx.modules.len(),
            wiki.pages.len(),
            memories.queued,
            memories.accepted,
            memories.rejected
        ),
        page_list,
        opts.now_label,
    );

    ReverseCodebaseOutcome {
        wiki,
        files_analyzed: ctx.files,
        modules_detected: ctx.modules.len(),
        symbols_extracted: ctx.modules.values().map(|m| m.symbols.len()).sum(),
        routes_detected: ctx.modules.values().map(|m| m.routes.len()).sum(),
        graph_nodes,
        graph_edges,
        memories_queued: memories.queued,
        memories_auto_accepted: memories.accepted,
        secrets_rejected: memories.rejected,
    }
}
