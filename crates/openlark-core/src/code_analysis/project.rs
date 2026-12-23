//! Turns per-file facts into modules, resolved dependencies and cross-module symbol references.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

use super::concepts::{detect, WordCounts};
use super::references::{resolve_references, Refs, Resolver};
use super::rust::ClapType;
use super::{
    analyze_file, is_code_language, is_test_path, lexer, parse_cargo, parse_package_json,
    CargoManifest, FileFacts, Named, PackageJson, Route,
};

/// One source file handed to the analyzer.
pub struct SourceFile<'a> {
    pub path: String,
    pub lang: &'static str,
    pub content: &'a str,
}

/// An exported symbol with its location and how many other modules use it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SymbolRef {
    pub name: String,
    pub kind: String,
    pub path: String,
    pub line: usize,
    /// Modules referencing it, with the number of referencing files.
    pub used_by: BTreeMap<String, usize>,
}

/// A surface plus the file declaring it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Located<T> {
    pub item: T,
    pub path: String,
}

#[derive(Debug, Clone, Default)]
pub struct ModuleFacts {
    pub slug: String,
    pub title: String,
    pub prefix: String,
    pub package: Option<String>,
    pub description: Option<String>,
    /// Indexes into the analyzed file list.
    pub files: Vec<usize>,
    pub docs: Vec<(String, String)>,
    /// Ranked: cross-module usage first, then declaration kind.
    pub symbols: Vec<SymbolRef>,
    pub routes: Vec<Located<Route>>,
    pub cli_commands: Vec<Located<Named>>,
    pub mcp_tools: Vec<Located<Named>>,
    pub tables: Vec<Located<Named>>,
    pub env_vars: Vec<Located<Named>>,
    /// Internal dependencies and how many files import each (0: manifest only).
    pub deps: BTreeMap<String, usize>,
    pub dev_deps: BTreeSet<String>,
    pub external_deps: BTreeSet<String>,
    /// Concept -> evidence.
    pub concepts: BTreeMap<String, String>,
}

#[derive(Debug, Clone, Default)]
pub struct ProjectFacts {
    pub modules: BTreeMap<String, ModuleFacts>,
    /// Module slug of every input file.
    pub file_module: Vec<String>,
}

pub(super) fn dir_of(path: &str) -> &str {
    path.rsplit_once('/').map_or("", |(d, _)| d)
}

/// Conventional module directory for files outside any package.
fn conventional_root(path: &str, code_dirs: &HashSet<&str>) -> String {
    let parts: Vec<&str> = path.split('/').collect();
    let dirs = parts.len() - 1;
    let grouped = dirs >= 2
        && matches!(
            parts[0],
            "crates" | "packages" | "apps" | "services" | "libs" | "modules" | "src"
        );
    if grouped {
        return format!("{}/{}", parts[0], parts[1]);
    }
    if dirs >= 1 && code_dirs.contains(parts[0]) {
        return parts[0].to_string();
    }
    String::new()
}

pub(super) struct Manifests {
    pub(super) cargo: BTreeMap<String, CargoManifest>,
    pub(super) npm: BTreeMap<String, PackageJson>,
    /// Directory -> Go module path.
    pub(super) go: BTreeMap<String, String>,
    pub(super) python: BTreeMap<String, String>,
    pub(super) workspace_renames: BTreeMap<String, String>,
}

fn read_manifests(files: &[SourceFile]) -> Manifests {
    let mut m = Manifests {
        cargo: BTreeMap::new(),
        npm: BTreeMap::new(),
        go: BTreeMap::new(),
        python: BTreeMap::new(),
        workspace_renames: BTreeMap::new(),
    };
    for f in files {
        if is_test_path(&f.path) {
            continue;
        }
        let dir = dir_of(&f.path).to_string();
        match f.path.rsplit('/').next().unwrap_or("") {
            "Cargo.toml" => {
                let c = parse_cargo(f.content);
                if c.name.is_none() {
                    m.workspace_renames.extend(c.renames);
                } else {
                    if f.content.contains("[workspace.dependencies]") {
                        m.workspace_renames.extend(c.renames.clone());
                    }
                    m.cargo.insert(dir, c);
                }
            }
            "package.json" => {
                let p = parse_package_json(f.content);
                if p.name.is_some() {
                    m.npm.insert(dir, p);
                }
            }
            "go.mod" => {
                if let Some(name) = f
                    .content
                    .lines()
                    .find_map(|l| l.trim().strip_prefix("module "))
                {
                    m.go.insert(dir, name.trim().to_string());
                }
            }
            "pyproject.toml" | "setup.py" => {
                let name = dir.rsplit('/').next().unwrap_or("").to_string();
                m.python.insert(dir, name);
            }
            _ => {}
        }
    }
    m
}

/// Analyzes a whole repository.
pub fn analyze_project(files: &[SourceFile]) -> ProjectFacts {
    let manifests = read_manifests(files);
    let package_dirs: HashSet<&str> = manifests
        .cargo
        .keys()
        .chain(manifests.npm.keys())
        .chain(manifests.go.keys())
        .chain(manifests.python.keys())
        .map(String::as_str)
        .collect();
    let code_dirs: HashSet<&str> = files
        .iter()
        .filter(|f| is_code_language(f.lang) && f.path.contains('/'))
        .filter_map(|f| f.path.split('/').next())
        .collect();

    // Module root: the nearest enclosing package, else a conventional directory.
    let roots: Vec<String> = files
        .iter()
        .map(|f| {
            let mut dir = dir_of(&f.path);
            while !dir.is_empty() {
                if package_dirs.contains(dir) {
                    return dir.to_string();
                }
                dir = dir_of(dir);
            }
            conventional_root(&f.path, &code_dirs)
        })
        .collect();
    let slugs = assign_slugs(&roots);

    let mut out = ProjectFacts {
        file_module: roots.iter().map(|r| slugs[r].clone()).collect(),
        ..Default::default()
    };
    for (root, slug) in &slugs {
        let cargo = manifests.cargo.get(root);
        let npm = manifests.npm.get(root);
        out.modules.insert(
            slug.clone(),
            ModuleFacts {
                slug: slug.clone(),
                title: if root.is_empty() {
                    "root".to_string()
                } else {
                    root.rsplit('/').next().unwrap_or(root).to_string()
                },
                prefix: if root.is_empty() {
                    "./".to_string()
                } else {
                    format!("{root}/")
                },
                package: cargo
                    .and_then(|c| c.name.clone())
                    .or_else(|| npm.and_then(|p| p.name.clone()))
                    .or_else(|| manifests.go.get(root).cloned()),
                description: cargo
                    .and_then(|c| c.description.clone())
                    .or_else(|| npm.and_then(|p| p.description.clone())),
                ..Default::default()
            },
        );
    }

    let facts: Vec<Option<FileFacts>> = files
        .iter()
        .map(|f| {
            (is_code_language(f.lang) && !is_test_path(&f.path))
                .then(|| analyze_file(f.lang, f.content))
        })
        .collect();

    collect_surfaces(files, &facts, &mut out);
    resolve_manifest_deps(&manifests, &slugs, &mut out);
    let resolver = Resolver::new(files, &manifests, &slugs, &out);
    let refs = resolve_references(files, &facts, &resolver, &mut out);
    rank_symbols(&mut out, refs);
    detect_concepts(files, &facts, &mut out);
    out
}

fn assign_slugs(roots: &[String]) -> BTreeMap<String, String> {
    let unique: BTreeSet<&String> = roots.iter().collect();
    let short = |r: &str| {
        if r.is_empty() {
            "root".to_string()
        } else {
            crate::llm_wiki::normalize_slug(r.rsplit('/').next().unwrap_or(r))
        }
    };
    let mut counts: HashMap<String, usize> = HashMap::new();
    for r in &unique {
        *counts.entry(short(r)).or_insert(0) += 1;
    }
    unique
        .into_iter()
        .map(|r| {
            let s = short(r);
            // Same directory name in two places (`crates/auth`, `packages/auth`): keep both.
            let slug = if counts[&s] > 1 && !r.is_empty() {
                crate::llm_wiki::normalize_slug(&r.replace('/', "-"))
            } else {
                s
            };
            (r.clone(), slug)
        })
        .collect()
}

fn collect_surfaces(files: &[SourceFile], facts: &[Option<FileFacts>], out: &mut ProjectFacts) {
    let mut clap: BTreeMap<String, Vec<(ClapType, String)>> = BTreeMap::new();
    for (i, f) in files.iter().enumerate() {
        let slug = out.file_module[i].clone();
        let m = out
            .modules
            .get_mut(&slug)
            .expect("module exists for every file");
        m.files.push(i);
        let Some(ff) = &facts[i] else { continue };
        if let Some(doc) = &ff.doc {
            m.docs.push((f.path.clone(), doc.clone()));
        }
        m.symbols.extend(ff.symbols.iter().map(|s| SymbolRef {
            name: s.name.clone(),
            kind: s.kind.clone(),
            path: f.path.clone(),
            line: s.line,
            used_by: BTreeMap::new(),
        }));
        for r in &ff.routes {
            match m.routes.iter_mut().find(|x| x.item.path == r.path) {
                Some(x) => x.item.methods.extend(r.methods.iter().cloned()),
                None => m.routes.push(Located {
                    item: r.clone(),
                    path: f.path.clone(),
                }),
            }
        }
        extend_named(&mut m.cli_commands, &ff.cli_commands, &f.path);
        extend_named(&mut m.mcp_tools, &ff.mcp_tools, &f.path);
        extend_named(&mut m.tables, &ff.tables, &f.path);
        extend_named(&mut m.env_vars, &ff.env_vars, &f.path);
        for t in &ff.clap_types {
            clap.entry(slug.clone())
                .or_default()
                .push((t.clone(), f.path.clone()));
        }
    }
    for (slug, types) in clap {
        let commands = clap_commands(&types);
        out.modules
            .get_mut(&slug)
            .expect("known module")
            .cli_commands
            .extend(commands);
    }
    for m in out.modules.values_mut() {
        // Crate-root docs describe the module; other files only support them.
        m.docs.sort_by_key(|(p, _)| {
            let file = p.rsplit('/').next().unwrap_or("");
            let root = matches!(
                file,
                "lib.rs" | "main.rs" | "index.ts" | "mod.rs" | "__init__.py"
            );
            (!root, p.matches('/').count(), p.clone())
        });
        m.docs.truncate(4);
    }
}

fn extend_named(list: &mut Vec<Located<Named>>, items: &[Named], path: &str) {
    for n in items {
        if !list.iter().any(|x| x.item.name == n.name) {
            list.push(Located {
                item: n.clone(),
                path: path.to_string(),
            });
        }
    }
}

/// Full command lines (`wiki reverse`) by walking clap types from each parser.
fn clap_commands(types: &[(ClapType, String)]) -> Vec<Located<Named>> {
    let by_name: HashMap<&str, &(ClapType, String)> =
        types.iter().map(|t| (t.0.name.as_str(), t)).collect();
    let mut out: Vec<Located<Named>> = Vec::new();
    let mut seen: HashSet<String> = HashSet::new();

    fn walk(
        ty: &str,
        prefix: &str,
        depth: usize,
        by_name: &HashMap<&str, &(ClapType, String)>,
        seen: &mut HashSet<String>,
        out: &mut Vec<Located<Named>>,
    ) {
        let Some((t, path)) = by_name.get(ty).map(|t| (&t.0, &t.1)) else {
            return;
        };
        if depth > 6 {
            return;
        }
        if !t.is_enum {
            for n in &t.nested {
                walk(n, prefix, depth + 1, by_name, seen, out);
            }
            return;
        }
        seen.insert(t.name.clone());
        for v in &t.variants {
            let full = if v.flatten {
                prefix.to_string()
            } else {
                format!("{prefix} {}", v.command).trim().to_string()
            };
            if !v.flatten && !out.iter().any(|x| x.item.name == full) {
                out.push(Located {
                    item: Named {
                        name: full.clone(),
                        line: v.line,
                    },
                    path: path.clone(),
                });
            }
            for n in &v.nested {
                walk(n, &full, depth + 1, by_name, seen, out);
            }
        }
    }

    for (t, _) in types.iter().filter(|t| t.0.is_parser) {
        walk(&t.name, "", 0, &by_name, &mut seen, &mut out);
    }
    // Subcommand enums no parser reaches (e.g. parsed in another crate).
    for (t, _) in types {
        if t.is_enum && !seen.contains(&t.name) {
            walk(&t.name, "", 0, &by_name, &mut seen, &mut out);
        }
    }
    out
}

fn resolve_manifest_deps(ms: &Manifests, slugs: &BTreeMap<String, String>, out: &mut ProjectFacts) {
    let crates: HashMap<&str, &str> = ms
        .cargo
        .iter()
        .filter_map(|(d, c)| Some((c.name.as_deref()?, slugs.get(d)?.as_str())))
        .collect();
    let npm: HashMap<&str, &str> = ms
        .npm
        .iter()
        .filter_map(|(d, p)| Some((p.name.as_deref()?, slugs.get(d)?.as_str())))
        .collect();
    let mut add = |slug: &str, name: &str, dev: bool, known: &HashMap<&str, &str>| {
        let m = out.modules.get_mut(slug).expect("known module");
        match known.get(name) {
            Some(target) if *target == slug => {}
            Some(target) if dev => {
                m.dev_deps.insert(target.to_string());
            }
            Some(target) => {
                m.deps.entry(target.to_string()).or_insert(0);
            }
            None if !dev => {
                m.external_deps.insert(name.to_string());
            }
            None => {}
        }
    };
    for (dir, c) in &ms.cargo {
        let Some(slug) = slugs.get(dir) else { continue };
        for (set, dev) in [(&c.deps, false), (&c.dev_deps, true)] {
            for alias in set {
                let real = c.renames.get(alias).or_else(|| {
                    c.inherited
                        .contains(alias)
                        .then(|| ms.workspace_renames.get(alias))
                        .flatten()
                });
                add(slug, real.unwrap_or(alias), dev, &crates);
            }
        }
    }
    for (dir, p) in &ms.npm {
        let Some(slug) = slugs.get(dir) else { continue };
        for (set, dev) in [(&p.deps, false), (&p.dev_deps, true)] {
            for name in set {
                add(slug, name, dev, &npm);
            }
        }
    }
}

fn rank_symbols(out: &mut ProjectFacts, refs: Refs) {
    let kind_rank = |k: &str| match k {
        "trait" | "interface" | "protocol" => 0,
        "struct" | "class" | "enum" | "object" | "record" => 1,
        "fn" | "function" | "func" | "def" | "fun" => 2,
        "type" | "macro" | "union" => 3,
        "method" => 5,
        _ => 4,
    };
    for (slug, m) in &mut out.modules {
        for s in &mut m.symbols {
            if let Some(used) = refs.get(&(slug.clone(), s.name.clone())) {
                s.used_by = used.clone();
            }
        }
        m.symbols.sort_by(|a, b| {
            let score = |s: &SymbolRef| (s.used_by.len(), s.used_by.values().sum::<usize>());
            score(b)
                .cmp(&score(a))
                .then(kind_rank(&a.kind).cmp(&kind_rank(&b.kind)))
                .then(
                    a.path
                        .matches('/')
                        .count()
                        .cmp(&b.path.matches('/').count()),
                )
                .then(a.path.cmp(&b.path))
                .then(a.line.cmp(&b.line))
        });
    }
}

fn detect_concepts(files: &[SourceFile], facts: &[Option<FileFacts>], out: &mut ProjectFacts) {
    for m in out.modules.values_mut() {
        let mut words = WordCounts::default();
        let mut lines = 0;
        for &i in &m.files {
            if facts[i].is_some() {
                words.add(&lexer::mask(files[i].lang, files[i].content).code);
                lines += files[i].content.lines().count();
            }
        }
        m.concepts = detect(&m.external_deps, &words, lines);
        if !m.cli_commands.is_empty() {
            m.concepts
                .entry("cli-tooling".to_string())
                .or_insert_with(|| "declares CLI commands".to_string());
        }
        if !m.mcp_tools.is_empty() {
            m.concepts
                .entry("mcp-agent-protocol".to_string())
                .or_insert_with(|| "declares MCP tools".to_string());
        }
    }
}

#[cfg(test)]
#[path = "project_tests.rs"]
mod tests;
