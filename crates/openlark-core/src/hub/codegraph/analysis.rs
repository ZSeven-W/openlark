//! Per-blob facts. Offsets are from masked tokens, never from comments,
//! example strings or expressions in templates. SQL and documentation are
//! intentionally parsed separately, with their own source locations.
use super::{Kind, Relation};
use crate::code_analysis::{self, lexer, Import};
use regex::Regex;
use std::{collections::BTreeSet, sync::OnceLock};

macro_rules! re {
    ($p:expr) => {{
        static RE: OnceLock<Regex> = OnceLock::new();
        RE.get_or_init(|| Regex::new($p).expect("constant source expression"))
    }};
}
#[derive(Default)]
pub(super) struct Facts {
    pub items: Vec<Item>,
    pub api: BTreeSet<String>,
    pub imports: Vec<Import>,
    pub links: Vec<Link>,
}
pub(super) struct Item {
    pub label: String,
    pub kind: Kind,
    pub line: usize,
}
pub(super) struct Link {
    pub from: usize,
    pub to: String,
    pub line: usize,
    pub relation: Relation,
    pub inferred: bool,
    pub target: Option<usize>,
}
impl Facts {
    pub fn size(&self) -> usize {
        self.items.len() + self.links.len() + self.imports.len()
    }
    fn item(&mut self, label: &str, kind: Kind, line: usize) -> usize {
        let idx = self.items.len();
        self.items.push(Item {
            label: label.chars().take(144).collect(),
            kind,
            line,
        });
        idx
    }
    fn reference(
        &mut self,
        from: usize,
        to: &str,
        line: usize,
        relation: Relation,
        inferred: bool,
    ) {
        if !to.is_empty() && to.len() <= 144 {
            self.links.push(Link {
                from,
                to: to.into(),
                line,
                relation,
                inferred,
                target: None,
            });
        }
    }
    fn direct(&mut self, from: usize, target: usize, line: usize, relation: Relation) {
        self.links.push(Link {
            from,
            to: String::new(),
            line,
            relation,
            inferred: false,
            target: Some(target),
        });
    }
}

fn markdown(body: &str, facts: &mut Facts) {
    let mut current = None;
    for (i, row) in body.lines().enumerate() {
        let name = row.trim_start().trim_start_matches('#').trim_start();
        let tag = name
            .split([' ', ':', '：', '-', '/'])
            .next()
            .unwrap_or_default();
        let kind = match tag.to_ascii_lowercase().as_str() {
            "requirement" | "需求" | "spec" => Kind::Requirement,
            "adr" | "decision" | "决策" | "设计" => Kind::Decision,
            "pr" | "pull" => Kind::PullRequest,
            "commit" | "提交" => Kind::Commit,
            "test" | "测试" => Kind::Test,
            "release" | "发布" => Kind::Release,
            "feedback" | "反馈" => Kind::Feedback,
            "rollback" | "回滚" => Kind::Rollback,
            _ => Kind::Note,
        };
        if row.trim_start().starts_with('#') || kind != Kind::Note {
            let id = facts.item(name, kind, i + 1);
            current = Some(id);
        }
        let Some(id) = current else { continue };
        // Human-attested symbol references and explicit [[heading]] links.
        for cap in re!(r"`([\w$./:-]+)`|\[\[([^\]\r\n]{1,144})\]\]").captures_iter(row) {
            if let Some(target) = cap.get(1).or_else(|| cap.get(2)) {
                facts.reference(id, target.as_str().trim(), i + 1, Relation::Mentions, false);
            }
        }
        if facts.size() > 8000 {
            break;
        }
    }
}

struct Scope {
    start: usize,
    end: usize,
    id: usize,
}
fn block(code: &str, from: usize) -> Option<(usize, usize)> {
    let index = from + code[from..].find([';', '{'])?;
    if index - from > 3000 || code.as_bytes()[index] != b'{' {
        return None;
    }
    Some((index, lexer::matching_close(code, index)))
}

fn definitions(
    code: &str,
    rust: bool,
    line: &impl Fn(usize) -> usize,
    facts: &mut Facts,
) -> Vec<Scope> {
    let mut owners = Vec::new();
    let heads = if rust {
        re!(
            r"\b(?:impl(?:\s*<[^>{};]*>)?|struct|trait|enum)\s+([\w:]+)(?:\s*<[^>{};]*>)?(?:\s+for\s+([\w:]+))?"
        )
    } else {
        re!(
            r"\b(?:class|interface)\s+([\w$]+)(?:\s*<[^>{};]*>)?(?:\s+(?:implements|extends)\s+([\w$]+))?"
        )
    };
    let leaf = |s: &str| s.rsplit("::").next().unwrap_or("").to_owned();
    for c in heads.captures_iter(code).take(1500) {
        let m = c.get(0).unwrap();
        let at = line(m.start());
        let is_impl = rust && m.as_str().starts_with("impl");
        let first = leaf(&c[1]);
        let name = if is_impl && c.get(2).is_some() {
            leaf(&c[2])
        } else {
            first.clone()
        };
        let id = facts.item(
            &name,
            if is_impl {
                Kind::Implementation
            } else {
                Kind::Type
            },
            at,
        );
        if let Some(other) = c.get(2) {
            facts.reference(
                id,
                if rust { &first } else { other.as_str() },
                at,
                Relation::Implements,
                false,
            );
        }
        if let Some((start, end)) = block(code, m.end()) {
            owners.push(Scope { start, end, id });
        }
    }
    let mut contexts = vec![];
    let funcs = if rust {
        re!(r"\bfn\s+([\w]+)(?:\s*<[^;{}]*?>)?\s*\(")
    } else {
        re!(
            r"(?m)\bfunction\s*\*?\s*([\w$]+)(?:\s*<[^;{}]*?>)?\s*\(|\b(?:const|let)\s+([\w$]+)(?:\s*:[^=;\r\n]{1,100})?\s*=\s*(?:async\s+)?(?:\([^)]*\)|[\w$]+)\s*=>|(?:^|[;{}])\s*(?:(?:public|protected|private|static|async|override|readonly)\s+)*([\w$]+)\s*\([^)]*\)\s*(?::\s*[\w$<>\[\]| ]+)?\s*\{"
        )
    };
    for c in funcs.captures_iter(code).take(4500) {
        let m = c.get(0).unwrap();
        let nm = c.get(1).or_else(|| c.get(2)).or_else(|| c.get(3)).unwrap();
        if skipped(nm.as_str()) {
            continue;
        }
        let owner = owners
            .iter()
            .rev()
            .find(|o| o.start <= nm.start() && o.end > nm.start());
        if c.get(3).is_some() && owner.is_none() {
            continue;
        }
        let name = owner.map_or_else(
            || nm.as_str().to_owned(),
            |o| format!("{}::{}", facts.items[o.id].label, nm.as_str()),
        );
        let at = line(nm.start());
        let prior = &code[..m.start()];
        let is_test = rust
            && re!(r"#\[\s*(?:\w+::)?test\s*\]\s*(?:pub\s+)?(?:async\s+)?$")
                .is_match(&prior[prior.char_indices().rev().nth(128).map_or(0, |(i, _)| i)..]);
        let id = facts.item(&name, if is_test { Kind::Test } else { Kind::Function }, at);
        if let Some(scope) = owner {
            facts.direct(scope.id, id, at, Relation::Defines);
        }
        let range = if c.get(2).is_some() {
            let start = m.end() + code[m.end()..].len() - code[m.end()..].trim_start().len();
            let end = if code.as_bytes().get(start) == Some(&b'{') {
                lexer::matching_close(code, start)
            } else {
                start
                    + code[start..]
                        .find([';', '\n'])
                        .unwrap_or(code.len() - start)
            };
            Some((start, end))
        } else if c.get(3).is_some() {
            Some((m.end() - 1, lexer::matching_close(code, m.end() - 1)))
        } else {
            let after = lexer::matching_close(code, m.end() - 1);
            block(code, after)
        };
        if let Some((start, end)) = range {
            contexts.push(Scope { start, end, id });
        }
    }
    contexts
}

fn skipped(s: &str) -> bool {
    matches!(
        s,
        "fn" | "if"
            | "while"
            | "for"
            | "catch"
            | "match"
            | "return"
            | "function"
            | "switch"
            | "new"
            | "let"
            | "Some"
            | "Ok"
            | "Err"
            | "typeof"
            | "assert"
            | "assert_eq"
            | "println"
            | "format"
            | "vec"
            | "expect"
            | "unwrap"
    )
}

fn sql_facts(code: &str, line: &impl Fn(usize) -> usize, facts: &mut Facts, contexts: &[Scope]) {
    for c in re!(r#"(?i)\bCREATE\s+TABLE\s+(?:IF\s+NOT\s+EXISTS\s+)?["`\[]?(\w+)["`\]]?\s*\("#)
        .captures_iter(code)
        .take(512)
    {
        let m = c.get(0).unwrap();
        let table = facts.item(&c[1], Kind::Table, line(m.start()));
        let mut depth = 0;
        let mut start = m.end();
        for (i, b) in code
            .bytes()
            .enumerate()
            .take(lexer::matching_close(code, m.end() - 1))
            .skip(start)
        {
            match b {
                b'(' | b'[' => depth += 1,
                b')' | b']' if depth > 0 => depth -= 1,
                b',' | b')' if depth == 0 => {
                    if let Some(field) = re!(r#"^\s*["`\[]?(\w+)"#)
                        .captures(&code[start..i])
                        .and_then(|c| c.get(1))
                    {
                        let key = field.as_str();
                        if !matches!(
                            key.to_ascii_uppercase().as_str(),
                            "PRIMARY" | "FOREIGN" | "CHECK" | "UNIQUE" | "CONSTRAINT" | "KEY"
                        ) {
                            let at = line(start + field.start());
                            let id = facts.item(&format!("{}.{}", &c[1], key), Kind::Column, at);
                            facts.direct(table, id, at, Relation::Defines);
                        }
                    }
                    start = i + 1;
                }
                _ => {}
            }
            if facts.size() > 8000 {
                return;
            }
        }
    }
    for c in re!(r#"(?i)\b(FROM|JOIN|INSERT\s+INTO|UPDATE|DELETE\s+FROM)\s+["`\[]?(\w+)"#)
        .captures_iter(code)
        .take(3000)
    {
        let m = c.get(0).unwrap();
        if let Some(scope) = contexts
            .iter()
            .rev()
            .find(|o| o.start <= m.start() && o.end > m.start())
        {
            facts.reference(scope.id, &c[2], line(m.start()), Relation::UsesTable, true);
        }
    }
}

pub(super) fn parse(lang: &str, source: &str, lines: &[usize]) -> Result<Facts, String> {
    let mut facts = Facts::default();
    if lang == "Markdown" {
        markdown(source, &mut facts);
        return Ok(facts);
    }
    let existing = code_analysis::analyze_file(lang, source);
    let masked = lexer::mask(lang, source);
    let code = &masked.code;
    let line = |offset| lines.partition_point(|i| *i <= offset).max(1);
    let rust = lang == "Rust";
    let typed = rust || matches!(lang, "TypeScript" | "TSX" | "JSX" | "JavaScript" | "ArkTS");
    let mut contexts = if typed {
        definitions(code, rust, &line, &mut facts)
    } else {
        vec![]
    };
    let mut seen = BTreeSet::new();
    for def in &facts.items {
        seen.insert((def.label.clone(), def.line));
    }
    for sym in existing.symbols {
        facts.api.insert(sym.name.clone());
        if seen.insert((sym.name.clone(), sym.line)) {
            facts.item(&sym.name, Kind::Symbol, sym.line);
        }
    }
    if !rust && typed {
        for c in re!(r#"(?m)\b(?:it|test)\s*\(\s*["'`]([^"'`\r\n]{1,128})["'`]\s*,"#)
            .captures_iter(&masked.text)
            .take(900)
        {
            let m = c.get(0).unwrap();
            if !lexer::is_code(&masked, m.start()) {
                continue;
            }
            let id = facts.item(&c[1], Kind::Test, line(m.start()));
            let open = m.start() + m.as_str().find('(').unwrap();
            contexts.push(Scope {
                start: m.end(),
                end: lexer::matching_close(code, open),
                id,
            });
        }
    }
    if typed {
        let calls = re!(r"\b([a-zA-Z_$][\w$]*(?:(?:::|\.)[\w$]+)*)(?:::\s*<[^;{}()]*>)?\s*\(");
        for scope in &contexts {
            let Some(part) = code.get(scope.start..scope.end) else {
                continue;
            };
            for c in calls.captures_iter(part) {
                let full = &c[1];
                if skipped(full) {
                    continue;
                }
                let name = full.replace('.', "::");
                let at = scope.start + c.get(1).unwrap().start();
                let before = part[..at - scope.start].trim_end();
                if before.ends_with("fn") || before.ends_with("function") {
                    continue;
                }
                let dynamic = before.ends_with('.') || full.contains('.');
                let rel = if facts.items[scope.id].kind == Kind::Test {
                    Relation::Tests
                } else {
                    Relation::Calls
                };
                facts.reference(scope.id, &name, line(at), rel, dynamic);
                if facts.size() > 8000 {
                    return Err("File has too many references".into());
                }
            }
        }
    }
    sql_facts(&masked.text, &line, &mut facts, &contexts);
    for route in existing.routes {
        let id = facts.item(&route.path, Kind::Route, route.line);
        let start = lines[route.line - 1];
        let end = lines.get(route.line + 4).copied().unwrap_or(code.len());
        let part = &masked.text[start..end];
        if let Some(offset) = part.find(&route.path) {
            let tail = &part[offset + route.path.len()..];
            let segment = tail.split(".route(").next().unwrap_or_default();
            for cap in
                re!(r"\b(?:get|put|post|delete|patch|any)\s*\(\s*([\w:]+)").captures_iter(segment)
            {
                facts.reference(id, &cap[1], route.line, Relation::Dispatches, false);
            }
        }
    }
    for x in existing.tables {
        if !facts
            .items
            .iter()
            .any(|i| i.kind == Kind::Table && i.label == x.name)
        {
            facts.item(&x.name, Kind::Table, x.line);
        }
    }
    for named in existing
        .mcp_tools
        .into_iter()
        .chain(existing.env_vars)
        .chain(existing.cli_commands)
    {
        facts.item(&named.name, Kind::Surface, named.line);
    }
    facts.imports = existing.imports;
    Ok(facts)
}
