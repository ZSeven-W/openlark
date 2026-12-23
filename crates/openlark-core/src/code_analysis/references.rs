//! Resolves imports to modules and finds the exported symbols each file really uses.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

use super::project::{dir_of, Manifests, ProjectFacts, SourceFile};
use super::rust::path_expressions;
use super::{lexer, FileFacts, Import};

/// Maps import sources to modules.
pub(super) struct Resolver {
    /// Module slug -> Rust extern-crate name -> target slug.
    externs: HashMap<String, HashMap<String, String>>,
    npm: Vec<(String, String)>,
    go: Vec<(String, String)>,
    python: HashMap<String, String>,
    files: HashMap<String, String>,
}

impl Resolver {
    pub(super) fn new(
        files: &[SourceFile],
        ms: &Manifests,
        slugs: &BTreeMap<String, String>,
        out: &ProjectFacts,
    ) -> Self {
        let lib_of: HashMap<&str, (&str, &str)> = ms
            .cargo
            .iter()
            .filter_map(|(d, c)| {
                Some((
                    c.name.as_deref()?,
                    (c.lib_name.as_deref()?, slugs.get(d)?.as_str()),
                ))
            })
            .collect();
        let mut externs = HashMap::new();
        for (dir, c) in &ms.cargo {
            let Some(slug) = slugs.get(dir) else { continue };
            let mut map: HashMap<String, String> = HashMap::new();
            for alias in c.deps.iter() {
                let renamed = c.renames.get(alias).or_else(|| {
                    c.inherited
                        .contains(alias)
                        .then(|| ms.workspace_renames.get(alias))
                        .flatten()
                });
                if let Some((lib, target)) = lib_of.get(renamed.unwrap_or(alias).as_str()) {
                    let name = if renamed.is_some() {
                        alias.replace('-', "_")
                    } else {
                        lib.to_string()
                    };
                    map.insert(name, target.to_string());
                }
            }
            // A binary target uses its own library by name.
            if let Some(lib) = &c.lib_name {
                map.insert(lib.clone(), slug.clone());
            }
            externs.insert(slug.clone(), map);
        }
        let mut npm: Vec<(String, String)> = ms
            .npm
            .iter()
            .filter_map(|(d, p)| Some((p.name.clone()?, slugs.get(d)?.clone())))
            .collect();
        npm.sort_by_key(|(n, _)| std::cmp::Reverse(n.len()));
        let mut go: Vec<(String, String)> = ms
            .go
            .iter()
            .filter_map(|(d, n)| Some((n.clone(), slugs.get(d)?.clone())))
            .collect();
        go.sort_by_key(|(n, _)| std::cmp::Reverse(n.len()));
        let mut file_map = HashMap::new();
        let mut python = HashMap::new();
        for (i, f) in files.iter().enumerate() {
            let slug = &out.file_module[i];
            file_map.insert(f.path.clone(), slug.clone());
            if f.lang == "Python" {
                // `pkg/sub/mod.py` is importable from its module root and the repository root.
                let stem = f.path.trim_end_matches(".py").trim_end_matches("/__init__");
                python.insert(stem.replace('/', "."), slug.clone());
                let prefix = &out.modules[slug].prefix;
                if let Some(rest) = stem.strip_prefix(prefix.as_str()) {
                    let rest = rest.strip_prefix("src/").unwrap_or(rest);
                    python
                        .entry(rest.replace('/', "."))
                        .or_insert_with(|| slug.clone());
                }
            }
        }
        Self {
            externs,
            npm,
            go,
            python,
            files: file_map,
        }
    }

    fn script(&self, from: &str, spec: &str) -> Option<&str> {
        if spec.starts_with('.') {
            let mut parts: Vec<&str> = dir_of(from).split('/').filter(|p| !p.is_empty()).collect();
            for seg in spec.split('/') {
                match seg {
                    "." | "" => {}
                    ".." => {
                        parts.pop()?;
                    }
                    s => parts.push(s),
                }
            }
            let base = parts.join("/");
            let stem = base
                .strip_suffix(".js")
                .or_else(|| base.strip_suffix(".mjs"))
                .or_else(|| base.strip_suffix(".jsx"))
                .unwrap_or(&base);
            let exts = [
                ".ts",
                ".tsx",
                ".mts",
                ".js",
                ".jsx",
                ".mjs",
                ".ets",
                "/index.ts",
                "/index.tsx",
                "/index.js",
            ];
            return std::iter::once(base.clone())
                .chain(exts.iter().map(|e| format!("{stem}{e}")))
                .find_map(|p| self.files.get(&p))
                .map(String::as_str);
        }
        self.npm
            .iter()
            .find(|(n, _)| {
                spec == n
                    || spec
                        .strip_prefix(n.as_str())
                        .is_some_and(|r| r.starts_with('/'))
            })
            .map(|(_, s)| s.as_str())
    }

    fn go(&self, spec: &str) -> Option<&str> {
        self.go
            .iter()
            .find(|(n, _)| {
                spec == n
                    || spec
                        .strip_prefix(n.as_str())
                        .is_some_and(|r| r.starts_with('/'))
            })
            .map(|(_, s)| s.as_str())
    }

    fn py(&self, spec: &str) -> Option<&str> {
        let mut s = spec;
        loop {
            if let Some(slug) = self.python.get(s) {
                return Some(slug);
            }
            s = s.rsplit_once('.')?.0;
        }
    }
}

/// (module, symbol) -> referencing module -> number of files.
pub(super) type Refs = HashMap<(String, String), BTreeMap<String, usize>>;

pub(super) fn resolve_references(
    files: &[SourceFile],
    facts: &[Option<FileFacts>],
    resolver: &Resolver,
    out: &mut ProjectFacts,
) -> Refs {
    // Module -> exported top-level names.
    let exports: HashMap<String, HashSet<String>> = out
        .modules
        .iter()
        .map(|(s, m)| {
            (
                s.clone(),
                m.symbols.iter().map(|x| x.name.clone()).collect(),
            )
        })
        .collect();
    let mut refs: Refs = HashMap::new();
    for (i, f) in files.iter().enumerate() {
        let Some(ff) = &facts[i] else { continue };
        let from = out.file_module[i].clone();
        let mut modules: BTreeSet<String> = BTreeSet::new();
        let mut symbols: BTreeSet<(String, String)> = BTreeSet::new();
        let has = |m: &str, n: &str| exports.get(m).is_some_and(|e| e.contains(n));
        match f.lang {
            "Rust" => {
                let empty = HashMap::new();
                let externs = resolver.externs.get(&from).unwrap_or(&empty);
                rust_refs(f.content, ff, externs, &exports, &mut modules, &mut symbols);
            }
            _ => {
                for im in &ff.imports {
                    let target = match f.lang {
                        "Go" => resolver.go(&im.source),
                        "Python" if im.source.starts_with('.') => None,
                        "Python" => resolver.py(&im.source),
                        _ => resolver.script(&f.path, &im.source),
                    };
                    let Some(target) = target else { continue };
                    modules.insert(target.to_string());
                    if im.name != "*" && has(target, &im.name) {
                        symbols.insert((target.to_string(), im.name.clone()));
                    } else if im.name == "*" && im.local.len() > 1 {
                        namespace_refs(f, im, target, &exports, &mut symbols);
                    }
                }
            }
        }
        modules.extend(symbols.iter().map(|(m, _)| m.clone()));
        modules.remove(&from);
        let m = out.modules.get_mut(&from).expect("known module");
        for target in modules {
            *m.deps.entry(target).or_insert(0) += 1;
        }
        for (target, name) in symbols {
            if target != from {
                *refs
                    .entry((target, name))
                    .or_default()
                    .entry(from.clone())
                    .or_insert(0) += 1;
            }
        }
    }
    refs
}

/// `ns.Name` uses of a namespace import.
fn namespace_refs(
    f: &SourceFile,
    im: &Import,
    target: &str,
    exports: &HashMap<String, HashSet<String>>,
    symbols: &mut BTreeSet<(String, String)>,
) {
    let Some(names) = exports.get(target) else {
        return;
    };
    let code = lexer::mask(f.lang, f.content).code;
    let needle = format!("{}.", im.local);
    for (at, _) in code.match_indices(&needle) {
        if at > 0
            && (code.as_bytes()[at - 1].is_ascii_alphanumeric()
                || matches!(code.as_bytes()[at - 1], b'_' | b'.'))
        {
            continue;
        }
        let rest = &code[at + needle.len()..];
        let end = rest
            .find(|c: char| !c.is_alphanumeric() && c != '_')
            .unwrap_or(rest.len());
        if names.contains(&rest[..end]) {
            symbols.insert((target.to_string(), rest[..end].to_string()));
        }
    }
}

fn rust_refs(
    content: &str,
    ff: &FileFacts,
    externs: &HashMap<String, String>,
    exports: &HashMap<String, HashSet<String>>,
    modules: &mut BTreeSet<String>,
    symbols: &mut BTreeSet<(String, String)>,
) {
    let none = HashSet::new();
    let of = |m: &str| exports.get(m).unwrap_or(&none);
    // Local name -> owning module, for `use krate::module;` followed by `module::Item`.
    let mut aliases: HashMap<&str, &str> = HashMap::new();
    let mut globs: Vec<&str> = Vec::new();
    for im in &ff.imports {
        let root = im
            .source
            .split("::")
            .next()
            .filter(|r| !r.is_empty())
            .unwrap_or(&im.name);
        let Some(target) = externs.get(root) else {
            continue;
        };
        modules.insert(target.clone());
        if im.name == "*" {
            globs.push(target);
        } else {
            if of(target).contains(&im.name) {
                symbols.insert((target.clone(), im.name.clone()));
            }
            aliases.insert(&im.local, target);
        }
    }
    let mut masked = lexer::mask("Rust", content);
    for (from, to) in super::rust::extract(&masked).1 {
        super::blank(&mut masked.code, from, to);
    }
    for path in path_expressions(&masked.code) {
        let target = externs
            .get(path[0])
            .map(String::as_str)
            .or_else(|| aliases.get(path[0]).copied());
        let Some(target) = target else { continue };
        if externs.contains_key(path[0]) {
            modules.insert(target.to_string());
        }
        let names = of(target);
        for (i, seg) in path.iter().enumerate() {
            if names.contains(*seg) {
                symbols.insert((target.to_string(), seg.to_string()));
            }
            if i + 1 < path.len() {
                let method = format!("{seg}::{}", path[i + 1]);
                if names.contains(&method) {
                    symbols.insert((target.to_string(), method));
                }
            }
        }
    }
    if !globs.is_empty() {
        let words: HashSet<&str> = masked
            .code
            .split(|c: char| !c.is_alphanumeric() && c != '_')
            .filter(|w| w.starts_with(|c: char| c.is_uppercase()))
            .collect();
        for target in globs {
            for name in of(target) {
                // Only types: lowercase names are too often local variables.
                if words.contains(name.as_str()) && !ff.local_names.contains(name) {
                    symbols.insert((target.to_string(), name.clone()));
                }
            }
        }
    }
}
