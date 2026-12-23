//! Source analysis behind the reverse-engineered LLM-Wiki and Code Knowledge Graph.
//!
//! Every fact is read from real code tokens: comments, string contents and test code are
//! masked first ([`lexer`]), items and imports are parsed per language ([`rust`], [`script`]),
//! and cross-module links are only drawn along resolved imports ([`project`]).

mod concepts;
pub mod lexer;
mod manifest;
pub mod project;
mod references;
pub mod rust;
mod script;
mod surfaces;

use std::collections::BTreeSet;

pub use manifest::{parse_cargo, parse_package_json, CargoManifest, PackageJson};
pub use project::{analyze_project, ModuleFacts, ProjectFacts, SymbolRef};

/// An exported (public) declaration.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SymbolDef {
    /// `Type::method` for inherent methods.
    pub name: String,
    pub kind: String,
    pub line: usize,
}

/// One imported name. `name` is `*` for globs and namespace imports.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Import {
    /// Module path or specifier, without the imported name.
    pub source: String,
    pub name: String,
    /// The name it is bound to in this file.
    pub local: String,
    pub line: usize,
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct Route {
    pub path: String,
    pub methods: BTreeSet<String>,
    pub line: usize,
}

/// A named surface (MCP tool, table, environment variable) and where it is declared.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct Named {
    pub name: String,
    pub line: usize,
}

/// Everything extracted from one file.
#[derive(Debug, Clone, Default)]
pub struct FileFacts {
    pub symbols: Vec<SymbolDef>,
    pub imports: Vec<Import>,
    pub local_names: BTreeSet<String>,
    pub clap_types: Vec<rust::ClapType>,
    pub routes: Vec<Route>,
    pub cli_commands: Vec<Named>,
    pub mcp_tools: Vec<Named>,
    pub tables: Vec<Named>,
    pub env_vars: Vec<Named>,
    /// First module-level documentation line.
    pub doc: Option<String>,
}

/// Languages whose files define a module (as opposed to docs, data and assets).
pub fn is_code_language(lang: &str) -> bool {
    matches!(
        lang,
        "Rust"
            | "TypeScript"
            | "TSX"
            | "JavaScript"
            | "JSX"
            | "ArkTS"
            | "Python"
            | "Go"
            | "Java"
            | "Kotlin"
            | "Swift"
            | "C"
            | "C++"
            | "SQL"
            | "Shell"
    )
}

/// Test, benchmark and example sources: listed in the inventory, never treated as API surface.
pub fn is_test_path(rel_path: &str) -> bool {
    let mut parts: Vec<&str> = rel_path.split('/').collect();
    let file = parts.pop().unwrap_or("");
    if parts.iter().any(|p| {
        matches!(
            *p,
            "tests"
                | "test"
                | "__tests__"
                | "__mocks__"
                | "benches"
                | "examples"
                | "fixtures"
                | "testdata"
                | "e2e"
                | "spec"
        )
    }) {
        return true;
    }
    let stem = file.split('.').next().unwrap_or("");
    file.contains(".test.")
        || file.contains(".spec.")
        || file == "conftest.py"
        || stem == "tests"
        || stem.ends_with("_test")
        || stem.ends_with("_tests")
        || (stem.starts_with("test_") && file.ends_with(".py"))
}

/// Extracts one file's facts.
pub fn analyze_file(lang: &str, content: &str) -> FileFacts {
    let mut masked = lexer::mask(lang, content);
    let mut facts = if lang == "Rust" {
        let (facts, tests) = rust::extract(&masked);
        for (from, to) in tests {
            blank(&mut masked.code, from, to);
            blank(&mut masked.text, from, to);
        }
        facts
    } else {
        script::extract(lang, &masked)
    };
    surfaces::extract(lang, &masked, &mut facts);
    facts.doc = module_doc(lang, content);
    facts
}

fn blank(buf: &mut String, from: usize, to: usize) {
    let spaces: String = buf[from..to]
        .bytes()
        .map(|b| if b == b'\n' { '\n' } else { ' ' })
        .collect();
    buf.replace_range(from..to, &spaces);
}

fn module_doc(lang: &str, content: &str) -> Option<String> {
    let lines: Vec<&str> = match lang {
        "Rust" => content
            .lines()
            .skip_while(|l| !l.trim().starts_with("//!"))
            .map_while(|l| l.trim().strip_prefix("//!"))
            .collect(),
        "Python" => {
            let body = content.trim_start_matches(|c: char| c == '\u{feff}' || c.is_whitespace());
            let quote = ["\"\"\"", "'''"]
                .into_iter()
                .find(|q| body.starts_with(q))?;
            body[3..].split(quote).next()?.lines().collect()
        }
        "Go" => {
            let at = content.find("// Package ")?;
            content[at..]
                .lines()
                .map_while(|l| l.strip_prefix("//"))
                .collect()
        }
        "TypeScript" | "TSX" | "JavaScript" | "JSX" | "ArkTS" => {
            let body = content.trim_start().strip_prefix("/**")?;
            body[..body.find("*/")?]
                .lines()
                .map(|l| l.trim().trim_start_matches('*'))
                .collect()
        }
        _ => return None,
    };
    // The first paragraph, without headings and annotations in front of it.
    let paragraph = lines
        .iter()
        .map(|l| l.trim())
        .skip_while(|l| l.len() <= 12 || l.starts_with(['[', '@', '#']))
        .take_while(|l| !l.is_empty() && !l.starts_with(['@', '#', '`']))
        .collect::<Vec<_>>()
        .join(" ");
    let mut doc: String = paragraph.chars().take(280).collect();
    if doc.len() < paragraph.len() {
        doc.truncate(doc.rfind(' ').unwrap_or(doc.len()));
        doc.push('…');
    }
    (!doc.is_empty()).then_some(doc)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn module_doc_is_the_whole_first_paragraph() {
        let rust = "#![allow(x)]\n//! # Title\n//! Reads configuration files,\n//! then merges them.\n//!\n//! More.\nfn a() {}";
        assert_eq!(
            module_doc("Rust", rust).as_deref(),
            Some("Reads configuration files, then merges them.")
        );
        let ts = "/**\n * Client for the search service.\n * @module x\n */\nexport {}";
        assert_eq!(
            module_doc("TypeScript", ts).as_deref(),
            Some("Client for the search service.")
        );
        let py = "\"\"\"Loads the training data.\"\"\"\nimport os";
        assert_eq!(
            module_doc("Python", py).as_deref(),
            Some("Loads the training data.")
        );
        assert_eq!(module_doc("Rust", "fn a() {}"), None);
    }
}
