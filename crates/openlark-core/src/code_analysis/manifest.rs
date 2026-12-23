//! Cargo.toml and package.json readers, limited to what module resolution needs.

use std::collections::{BTreeMap, BTreeSet};

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CargoManifest {
    pub name: Option<String>,
    pub description: Option<String>,
    /// `[lib] name`, or the package name with dashes replaced.
    pub lib_name: Option<String>,
    /// Real package names this crate builds against (normal, build and target tables).
    pub deps: BTreeSet<String>,
    pub dev_deps: BTreeSet<String>,
    /// `alias -> package` for `alias = { package = "…" }`.
    pub renames: BTreeMap<String, String>,
    /// Aliases inherited with `workspace = true`.
    pub inherited: BTreeSet<String>,
}

fn unquote(s: &str) -> String {
    s.trim().trim_matches(['"', '\'']).to_string()
}

/// Drops a trailing `# comment` that is not inside a quoted string.
fn strip_comment(line: &str) -> &str {
    let mut quote = None;
    for (i, c) in line.char_indices() {
        match (quote, c) {
            (None, '#') => return &line[..i],
            (None, '"' | '\'') => quote = Some(c),
            (Some(q), _) if q == c => quote = None,
            _ => {}
        }
    }
    line
}

fn inline_value(table: &str, key: &str) -> Option<String> {
    table
        .trim()
        .trim_start_matches('{')
        .trim_end_matches('}')
        .split(',')
        .find_map(|kv| {
            let (k, v) = kv.split_once('=')?;
            (k.trim() == key).then(|| unquote(v))
        })
}

pub fn parse_cargo(toml: &str) -> CargoManifest {
    let mut m = CargoManifest::default();
    let mut section = String::new();
    let mut depth = 0i32;
    for raw in toml.lines() {
        let line = strip_comment(raw).trim();
        // Skip continuation lines of multi-line arrays and inline tables.
        let at_top = depth == 0;
        let opens = line.matches(['[', '{']).count() as i32;
        let closes = line.matches([']', '}']).count() as i32;
        if at_top && line.starts_with('[') {
            section = line.trim_matches(['[', ']']).trim().to_string();
            let (table, dep) = dep_section(&section);
            if let (Some(kind), Some(dep)) = (table, dep) {
                add_dep(&mut m, kind, &dep, "");
            }
            continue;
        }
        depth = (depth + opens - closes).max(0);
        if !at_top || line.is_empty() {
            continue;
        }
        let Some((key, value)) = line.split_once('=') else {
            continue;
        };
        let (key, value) = (key.trim(), value.trim());
        match section.as_str() {
            "package" => match key {
                "name" => m.name = Some(unquote(value)),
                "description" => m.description = Some(unquote(value)),
                _ => {}
            },
            "lib" if key == "name" => m.lib_name = Some(unquote(value)),
            _ => {
                let (kind, dep) = dep_section(&section);
                let Some(kind) = kind else { continue };
                match dep {
                    Some(dep) => {
                        if key == "package" {
                            m.renames.insert(dep, unquote(value));
                        } else if key == "workspace" {
                            m.inherited.insert(dep);
                        }
                    }
                    None => {
                        let (alias, dotted) = key.split_once('.').unwrap_or((key, ""));
                        let alias = unquote(alias);
                        let spec = if dotted == "workspace" {
                            "{ workspace = true }"
                        } else {
                            value
                        };
                        add_dep(&mut m, kind, &alias, spec);
                    }
                }
            }
        }
    }
    if m.lib_name.is_none() {
        m.lib_name = m.name.as_ref().map(|n| n.replace('-', "_"));
    }
    m
}

#[derive(Clone, Copy, PartialEq)]
enum DepKind {
    Normal,
    Dev,
}

/// Splits `target.'cfg(…)'.dependencies.foo` into its table kind and optional dependency name.
fn dep_section(section: &str) -> (Option<DepKind>, Option<String>) {
    for (table, kind) in [
        ("dev-dependencies", DepKind::Dev),
        ("build-dependencies", DepKind::Normal),
        ("dependencies", DepKind::Normal),
    ] {
        if section == table || section.ends_with(&format!(".{table}")) {
            return (Some(kind), None);
        }
        let marker = format!("{table}.");
        if let Some(at) = section.find(&marker) {
            if at == 0 || section[..at].ends_with('.') {
                return (Some(kind), Some(unquote(&section[at + marker.len()..])));
            }
        }
    }
    (None, None)
}

fn add_dep(m: &mut CargoManifest, kind: DepKind, alias: &str, spec: &str) {
    if alias.is_empty() {
        return;
    }
    if let Some(pkg) = inline_value(spec, "package") {
        m.renames.insert(alias.to_string(), pkg);
    }
    if inline_value(spec, "workspace").as_deref() == Some("true") {
        m.inherited.insert(alias.to_string());
    }
    match kind {
        DepKind::Normal => m.deps.insert(alias.to_string()),
        DepKind::Dev => m.dev_deps.insert(alias.to_string()),
    };
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PackageJson {
    pub name: Option<String>,
    pub description: Option<String>,
    pub deps: BTreeSet<String>,
    pub dev_deps: BTreeSet<String>,
}

pub fn parse_package_json(json: &str) -> PackageJson {
    let Ok(val) = serde_json::from_str::<serde_json::Value>(json) else {
        return PackageJson::default();
    };
    let text = |k: &str| val.get(k).and_then(|v| v.as_str()).map(str::to_string);
    let keys = |names: &[&str]| -> BTreeSet<String> {
        names
            .iter()
            .filter_map(|k| val.get(*k).and_then(|v| v.as_object()))
            .flat_map(|o| o.keys().cloned())
            .collect()
    };
    PackageJson {
        name: text("name"),
        description: text("description"),
        deps: keys(&["dependencies", "peerDependencies", "optionalDependencies"]),
        dev_deps: keys(&["devDependencies"]),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cargo_tables_renames_and_inheritance() {
        let m = parse_cargo(
            r#"
[package]
name = "my-app" # comment
[lib]
name = "app"
[features]
default = ["dep:x"]
[dependencies]
serde = { version = "1", features = [
  "derive",
] }
core_alias = { package = "my-core", path = "../core" }
shared.workspace = true
[dependencies.tabled]
workspace = true
[target.'cfg(not(target_arch = "wasm32"))'.dependencies]
native = "1"
[build-dependencies]
gen = "1"
[dev-dependencies]
helper = "1"
"#,
        );
        assert_eq!(m.name.as_deref(), Some("my-app"));
        assert_eq!(m.lib_name.as_deref(), Some("app"));
        let deps: Vec<&str> = m.deps.iter().map(String::as_str).collect();
        assert_eq!(
            deps,
            ["core_alias", "gen", "native", "serde", "shared", "tabled"]
        );
        assert_eq!(m.dev_deps.iter().next().map(String::as_str), Some("helper"));
        assert_eq!(m.renames["core_alias"], "my-core");
        assert!(m.inherited.contains("shared") && m.inherited.contains("tabled"));
    }
}
