//! Projects the module facts onto the Code Knowledge Graph.

use std::collections::{BTreeMap, BTreeSet};

use super::pages::primary_language;
use super::{methods, Ctx, SURFACES};
use crate::llm_wiki::{CodeKnowledgeGraph, KgNodeKind, KgRelation, KnowledgeGraphNode};

pub(super) fn build_graph(ctx: &Ctx, repo_root: Option<String>) -> CodeKnowledgeGraph {
    let mut kg = CodeKnowledgeGraph::new(ctx.title.clone(), repo_root);
    for c in ctx.concepts.keys() {
        kg.upsert_node(KnowledgeGraphNode {
            id: format!("concept:{c}"),
            label: c.clone(),
            kind: KgNodeKind::Concept,
            module: None,
            path: None,
            wiki_slug: Some(format!("concepts/{c}")),
            metadata: BTreeMap::new(),
        });
    }
    for m in ctx.modules.values() {
        let mod_id = format!("mod:{}", m.slug);
        let mut meta = BTreeMap::from([
            ("files".to_string(), m.files.len().to_string()),
            ("lines".to_string(), ctx.lines_of(&m.slug).to_string()),
            ("symbols".to_string(), m.symbols.len().to_string()),
            (
                "language".to_string(),
                primary_language(&ctx.sources[&m.slug]),
            ),
        ]);
        if let Some(d) = m
            .description
            .clone()
            .or_else(|| m.docs.first().map(|d| d.1.clone()))
        {
            meta.insert("doc".to_string(), d);
        }
        kg.upsert_node(KnowledgeGraphNode {
            id: mod_id.clone(),
            label: m.title.clone(),
            kind: KgNodeKind::Module,
            module: Some(m.slug.clone()),
            path: Some(m.prefix.clone()),
            wiki_slug: Some(format!("modules/{}", m.slug)),
            metadata: meta,
        });
        for (dep, files) in &m.deps {
            kg.add_weighted_edge(
                mod_id.clone(),
                format!("mod:{dep}"),
                KgRelation::DependsOn,
                "depends_on",
                *files,
            );
        }
        for c in m.concepts.keys().filter(|c| ctx.concepts.contains_key(*c)) {
            kg.add_edge(
                mod_id.clone(),
                format!("concept:{c}"),
                KgRelation::Implements,
                "implements",
            );
        }

        // Every widely shared symbol, then the module's own top declarations.
        let shared = m
            .symbols
            .iter()
            .filter(|s| !s.used_by.is_empty())
            .count()
            .min(16);
        let mut taken: BTreeSet<&str> = BTreeSet::new();
        for s in m
            .symbols
            .iter()
            .enumerate()
            .filter(|(i, s)| *i < shared || s.kind != "method")
            .map(|(_, s)| s)
        {
            if taken.len() >= shared.max(6) {
                break;
            }
            if !taken.insert(&s.name) {
                continue;
            }
            let sym_id = format!("sym:{}:{}", m.slug, s.name);
            kg.upsert_node(KnowledgeGraphNode {
                id: sym_id.clone(),
                label: s.name.clone(),
                kind: KgNodeKind::Symbol,
                module: Some(m.slug.clone()),
                path: Some(s.path.clone()),
                wiki_slug: Some(format!("modules/{}", m.slug)),
                metadata: BTreeMap::from([
                    ("symKind".to_string(), s.kind.clone()),
                    ("line".to_string(), s.line.to_string()),
                ]),
            });
            kg.add_edge(
                mod_id.clone(),
                sym_id.clone(),
                KgRelation::Contains,
                "exports",
            );
            for (user, files) in &s.used_by {
                kg.add_weighted_edge(
                    format!("mod:{user}"),
                    sym_id.clone(),
                    KgRelation::References,
                    "references",
                    *files,
                );
            }
        }

        let mut surface = |prefix: &str,
                           label: &str,
                           kind,
                           relation: KgRelation,
                           path: &str,
                           line: usize,
                           extra: Option<(&str, String)>| {
            let id = format!("{prefix}:{label}");
            let mut metadata = BTreeMap::from([("line".to_string(), line.to_string())]);
            metadata.extend(extra.map(|(k, v)| (k.to_string(), v)));
            kg.upsert_node(KnowledgeGraphNode {
                id: id.clone(),
                label: label.to_string(),
                kind,
                module: Some(m.slug.clone()),
                path: Some(path.to_string()),
                wiki_slug: Some(SURFACES.to_string()),
                metadata,
            });
            kg.add_edge(mod_id.clone(), id, relation, relation.as_str());
        };
        for r in &m.routes {
            surface(
                "route",
                &r.item.path,
                KgNodeKind::Route,
                KgRelation::ExposesRoute,
                &r.path,
                r.item.line,
                Some(("methods", methods(&r.item))),
            );
        }
        for n in &m.cli_commands {
            surface(
                "cli",
                &n.item.name,
                KgNodeKind::CliCommand,
                KgRelation::ExposesCli,
                &n.path,
                n.item.line,
                None,
            );
        }
        for n in &m.mcp_tools {
            surface(
                "mcp",
                &n.item.name,
                KgNodeKind::McpTool,
                KgRelation::ExposesMcp,
                &n.path,
                n.item.line,
                None,
            );
        }
        for n in &m.tables {
            surface(
                "table",
                &n.item.name,
                KgNodeKind::Table,
                KgRelation::PersistsTable,
                &n.path,
                n.item.line,
                None,
            );
        }
        for n in &m.env_vars {
            surface(
                "env",
                &n.item.name,
                KgNodeKind::EnvVar,
                KgRelation::ReadsEnv,
                &n.path,
                n.item.line,
                None,
            );
        }
    }
    kg
}
