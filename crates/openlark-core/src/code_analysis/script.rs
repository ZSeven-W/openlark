//! Exported declarations and imports for JavaScript/TypeScript/ArkTS, Python, Go, Java,
//! Kotlin and Swift.

use std::sync::OnceLock;

use regex::Regex;

use super::lexer::{is_code, line_of, matching_close, Masked};
use super::{FileFacts, Import, SymbolDef};

macro_rules! re {
    ($pat:expr) => {{
        static RE: OnceLock<Regex> = OnceLock::new();
        RE.get_or_init(|| Regex::new($pat).expect("valid pattern"))
    }};
}

pub fn extract(lang: &str, m: &Masked) -> FileFacts {
    let mut f = FileFacts::default();
    match lang {
        "TypeScript" | "TSX" | "JavaScript" | "JSX" | "ArkTS" => ecma(m, &mut f),
        "Python" => python(m, &mut f),
        "Go" => go(m, &mut f),
        "Java" => simple(
            m,
            &mut f,
            re!(
                r"(?m)^[ \t]*public\s+(?:(?:abstract|final|static|sealed)\s+)*(class|interface|enum|record)\s+(\w+)"
            ),
        ),
        "Kotlin" => simple(
            m,
            &mut f,
            re!(
                r"(?m)^(?:(?:public|data|sealed|open|abstract|suspend|inline|value|enum|annotation)\s+)*(class|interface|object|fun|typealias)\s+(?:<[^>]*>\s*)?(?:\w+\.)?(\w+)"
            ),
        ),
        "Swift" => simple(
            m,
            &mut f,
            re!(
                r"(?m)^[ \t]*(?:public|open)\s+(?:(?:final|static|class|indirect)\s+)*(class|struct|enum|protocol|actor|func|typealias)\s+(\w+)"
            ),
        ),
        _ => {}
    }
    f
}

fn push(f: &mut FileFacts, m: &Masked, at: usize, kind: &str, name: &str) {
    if f.symbols.iter().any(|s| s.name == name) {
        return;
    }
    f.symbols.push(SymbolDef {
        name: name.to_string(),
        kind: kind.to_string(),
        line: line_of(&m.code, at),
    });
}

fn simple(m: &Masked, f: &mut FileFacts, re: &Regex) {
    for c in re.captures_iter(&m.code) {
        push(f, m, c.get(2).unwrap().start(), &c[1], &c[2]);
    }
}

/// Brace depth at every match start, computed in one pass.
fn top_level(code: &str, offsets: &[usize]) -> Vec<bool> {
    let mut out = Vec::with_capacity(offsets.len());
    let mut depth = 0i32;
    let mut pos = 0;
    let bytes = code.as_bytes();
    for &o in offsets {
        for b in &bytes[pos..o] {
            match b {
                b'{' | b'(' | b'[' => depth += 1,
                b'}' | b')' | b']' => depth -= 1,
                _ => {}
            }
        }
        pos = o;
        out.push(depth <= 0);
    }
    out
}

fn ecma(m: &Masked, f: &mut FileFacts) {
    let decl = re!(
        r"(?m)^[ \t]*(export\s+)?(default\s+)?(?:declare\s+)?(?:abstract\s+)?(?:async\s+)?(function\*?|class|struct|interface|type|enum|const\s+enum|const|let|var|namespace)\s+([A-Za-z_$][\w$]*)"
    );
    let caps: Vec<_> = decl.captures_iter(&m.code).collect();
    let starts: Vec<usize> = caps.iter().map(|c| c.get(3).unwrap().start()).collect();
    let mut locals: Vec<(String, String, usize)> = Vec::new();
    for (c, top) in caps.iter().zip(top_level(&m.code, &starts)) {
        if !top {
            continue;
        }
        let kind = match &c[3] {
            "function*" => "function",
            k if k.ends_with("enum") => "enum",
            "let" | "var" => "const",
            k => k,
        };
        let at = c.get(4).unwrap().start();
        f.local_names.insert(c[4].to_string());
        if c.get(1).is_some() {
            push(f, m, at, kind, &c[4]);
        } else {
            locals.push((c[4].to_string(), kind.to_string(), at));
        }
    }

    // `export { a, b as c }` re-publishes local declarations; with `from` it is a re-export.
    let list = re!(
        r#"\b(import|export)\s+(?:type\s+)?((?:[\w$]+\s*,\s*)?(?:\{[^}]*\}|\*(?:\s*as\s+[\w$]+)?|[\w$]+))\s*(?:from\s*["']([^"'\n]+)["'])?"#
    );
    for c in list.captures_iter(&m.text) {
        let at = c.get(0).unwrap().start();
        if !is_code(m, at) || (at > 0 && m.code.as_bytes()[at - 1] == b'.') {
            continue;
        }
        let line = line_of(&m.code, at);
        let source = c.get(3).map(|s| s.as_str());
        let clause = &c[2];
        let braces = clause.find('{').map(|i| &clause[i + 1..clause.len() - 1]);
        if source.is_none() {
            if &c[1] == "export" {
                for item in braces.unwrap_or("").split(',') {
                    let item = item.trim().trim_start_matches("type ").trim();
                    let (local, public) = item.split_once(" as ").unwrap_or((item, item));
                    let (local, public) = (local.trim(), public.trim());
                    if let Some((_, kind, at)) = locals.iter().find(|(n, _, _)| n == local) {
                        let name = if public == "default" { local } else { public };
                        let (kind, at) = (kind.clone(), *at);
                        push(f, m, at, &kind, name);
                    }
                }
            }
            continue;
        }
        let source = source.unwrap().to_string();
        let mut add = |name: &str, local: &str| {
            if !name.is_empty() {
                f.imports.push(Import {
                    source: source.clone(),
                    name: name.to_string(),
                    local: local.to_string(),
                    line,
                });
            }
        };
        let head = clause
            .split('{')
            .next()
            .unwrap_or("")
            .trim()
            .trim_end_matches(',')
            .trim();
        if let Some(rest) = head.strip_prefix('*') {
            let local = rest.trim().strip_prefix("as").map(str::trim).unwrap_or("*");
            add("*", local);
        } else if !head.is_empty() {
            add("default", head);
        }
        for item in braces.unwrap_or("").split(',') {
            let item = item.trim().trim_start_matches("type ").trim();
            let (name, local) = item.split_once(" as ").unwrap_or((item, item));
            add(name.trim(), local.trim());
        }
    }
    let bare = re!(r#"(?:\bimport\s*|\brequire\s*\(\s*|\bimport\s*\(\s*)["']([^"'\n]+)["']"#);
    for c in bare.captures_iter(&m.text) {
        let at = c.get(0).unwrap().start();
        if is_code(m, at) {
            f.imports.push(Import {
                source: c[1].to_string(),
                name: "*".to_string(),
                local: String::new(),
                line: line_of(&m.code, at),
            });
        }
    }
}

fn python(m: &Masked, f: &mut FileFacts) {
    for c in re!(r"(?m)^(?:async\s+)?(def|class)\s+([A-Za-z]\w*)").captures_iter(&m.code) {
        f.local_names.insert(c[2].to_string());
        push(f, m, c.get(2).unwrap().start(), &c[1], &c[2]);
    }
    let from = re!(r"(?m)^[ \t]*from[ \t]+(\.*[\w.]*)[ \t]+import[ \t]+(\([^)]*\)|[^\n]+)");
    for c in from.captures_iter(&m.code) {
        let line = line_of(&m.code, c.get(1).unwrap().start());
        for item in c[2].trim_matches(['(', ')']).split(',') {
            let item = item.trim().trim_end_matches('\\').trim();
            let (name, local) = item.split_once(" as ").unwrap_or((item, item));
            if !name.trim().is_empty() {
                f.imports.push(Import {
                    source: c[1].to_string(),
                    name: name.trim().to_string(),
                    local: local.trim().to_string(),
                    line,
                });
            }
        }
    }
    for c in re!(r"(?m)^[ \t]*import[ \t]+([^\n]+)").captures_iter(&m.code) {
        let line = line_of(&m.code, c.get(1).unwrap().start());
        for item in c[1].split(',') {
            let item = item.trim();
            let (name, local) = item.split_once(" as ").unwrap_or((item, item));
            f.imports.push(Import {
                source: name.trim().to_string(),
                name: "*".to_string(),
                local: local.trim().to_string(),
                line,
            });
        }
    }
}

fn go(m: &Masked, f: &mut FileFacts) {
    for c in
        re!(r"(?m)^func\s+(?:\(\s*\w*\s*\*?\s*(\w+)[^)]*\)\s*)?([A-Z]\w*)").captures_iter(&m.code)
    {
        let at = c.get(2).unwrap().start();
        match c.get(1) {
            Some(ty) if ty.as_str().starts_with(|c: char| c.is_uppercase()) => {
                push(f, m, at, "method", &format!("{}.{}", ty.as_str(), &c[2]));
            }
            Some(_) => {}
            None => push(f, m, at, "func", &c[2]),
        }
    }
    for c in re!(r"(?m)^(type|const|var)\s+([A-Z]\w*)").captures_iter(&m.code) {
        push(f, m, c.get(2).unwrap().start(), &c[1], &c[2]);
    }
    let mut add = |chunk: &str, base: usize| {
        for c in re!(r#"(?m)(?:^|[ \t(;])([\w.]+[ \t]+)?"([^"\n]+)""#).captures_iter(chunk) {
            let source = c[2].to_string();
            let local = c
                .get(1)
                .map(|a| a.as_str().trim().to_string())
                .unwrap_or_else(|| source.rsplit('/').next().unwrap_or("").to_string());
            f.imports.push(Import {
                line: line_of(&m.code, base + c.get(2).unwrap().start()),
                source,
                name: "*".to_string(),
                local,
            });
        }
    };
    for mt in re!(r"(?m)^import\b[ \t]*").find_iter(&m.code) {
        if m.code.as_bytes().get(mt.end()) == Some(&b'(') {
            let close = matching_close(&m.code, mt.end());
            add(&m.text[mt.end()..close], mt.end());
        } else {
            let eol = m.text[mt.end()..]
                .find('\n')
                .map_or(m.text.len(), |i| mt.end() + i);
            add(&m.text[mt.end() - 1..eol], mt.end() - 1);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::lexer::mask;
    use super::*;

    fn run(lang: &str, src: &str) -> FileFacts {
        extract(lang, &mask(lang, src))
    }

    #[test]
    fn ecma_exports_and_imports() {
        let f = run(
            "TypeScript",
            r#"
import def, { a, type B as C } from "@acme/core";
import * as ns from '../shared/util';
import "side-effect";
export { x } from './x';
// export const commented = 1;
const s = "export const fake = 1";
export abstract class Doc { export() {} }
export const enum Mode { A }
export default async function boot() { const inner = 1; }
const local = 1, y = 2;
export { local as renamed };
const lazy = await import("@acme/lazy");
"#,
        );
        let names: Vec<&str> = f.symbols.iter().map(|s| s.name.as_str()).collect();
        assert_eq!(names, ["Doc", "Mode", "boot", "renamed"]);
        let got: Vec<String> = f
            .imports
            .iter()
            .map(|i| format!("{}#{}@{}", i.source, i.name, i.local))
            .collect();
        assert_eq!(
            got,
            [
                "@acme/core#default@def",
                "@acme/core#a@a",
                "@acme/core#B@C",
                "../shared/util#*@ns",
                "./x#x@x",
                "side-effect#*@",
                "@acme/lazy#*@"
            ]
        );
    }

    #[test]
    fn python_and_go() {
        let p = run("Python", "from .a import (b,\n  c as d)\nimport os, x.y as z\nclass K:\n  def m(self): pass\ndef _p(): pass\n");
        assert_eq!(p.symbols.len(), 1);
        assert_eq!(p.imports.len(), 4);
        assert_eq!(p.imports[1].local, "d");
        let g = run("Go", "package a\nimport (\n  \"fmt\"\n  st \"acme.dev/x/store\"\n)\nfunc (s *Store) Open() {}\nfunc New() {}\nfunc priv() {}\ntype Store struct{}\n");
        let names: Vec<&str> = g.symbols.iter().map(|s| s.name.as_str()).collect();
        assert_eq!(names, ["Store.Open", "New", "Store"]);
        assert_eq!(g.imports[1].source, "acme.dev/x/store");
        assert_eq!(g.imports[1].local, "st");
    }
}
