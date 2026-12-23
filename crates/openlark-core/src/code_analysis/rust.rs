//! Rust item, `use`-tree and clap extraction over masked source.

use super::lexer::{line_of, Masked};
use super::{FileFacts, Import, SymbolDef};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    Ident,
    Punct(u8),
}

#[derive(Debug, Clone, Copy)]
struct Tok {
    kind: Kind,
    start: usize,
    end: usize,
}

/// One clap-relevant type (`#[derive(Parser | Args | Subcommand)]`).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ClapType {
    pub name: String,
    pub is_parser: bool,
    pub is_enum: bool,
    /// `#[command(name = "…")]` on the type itself.
    pub command_name: Option<String>,
    /// For structs: types of `#[command(subcommand)]` / `#[command(flatten)]` fields.
    pub nested: Vec<String>,
    pub variants: Vec<ClapVariant>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ClapVariant {
    pub command: String,
    pub line: usize,
    pub nested: Vec<String>,
    /// `#[command(flatten)]`: the nested commands live at this level.
    pub flatten: bool,
}

fn tokenize(code: &str) -> Vec<Tok> {
    let b = code.as_bytes();
    let mut out = Vec::with_capacity(b.len() / 4);
    let mut i = 0;
    while i < b.len() {
        let c = b[i];
        if c.is_ascii_alphanumeric() || c == b'_' || c >= 0x80 {
            let start = i;
            while i < b.len() && (b[i].is_ascii_alphanumeric() || b[i] == b'_' || b[i] >= 0x80) {
                i += 1;
            }
            out.push(Tok {
                kind: Kind::Ident,
                start,
                end: i,
            });
        } else {
            if !c.is_ascii_whitespace() {
                out.push(Tok {
                    kind: Kind::Punct(c),
                    start: i,
                    end: i + 1,
                });
            }
            i += 1;
        }
    }
    out
}

struct Parser<'a> {
    masked: &'a Masked,
    toks: Vec<Tok>,
    facts: FileFacts,
    test_ranges: Vec<(usize, usize)>,
}

#[derive(Default)]
struct Attrs {
    /// Attribute bodies with string literals kept.
    bodies: Vec<String>,
}

impl Attrs {
    fn any(&self, f: impl Fn(&str) -> bool) -> bool {
        self.bodies.iter().any(|b| f(b))
    }

    fn is_test(&self) -> bool {
        self.any(|b| {
            let c: String = b.chars().filter(|c| !c.is_whitespace()).collect();
            c == "test"
                || c.ends_with("::test")
                || c.contains("::test(")
                || c.starts_with("cfg(test")
                || c.starts_with("cfg(all(test")
        })
    }

    fn derives(&self, name: &str) -> bool {
        self.any(|b| {
            b.trim_start().starts_with("derive")
                && b.split(|c: char| !c.is_alphanumeric() && c != '_')
                    .any(|w| w == name)
        })
    }

    fn clap_flag(&self, flag: &str) -> bool {
        self.any(|b| {
            let t = b.trim_start();
            (t.starts_with("command") || t.starts_with("clap"))
                && t.split(|c: char| !c.is_alphanumeric() && c != '_')
                    .any(|w| w == flag)
        })
    }

    fn clap_name(&self) -> Option<String> {
        self.bodies.iter().find_map(|b| {
            let t = b.trim_start();
            if !(t.starts_with("command") || t.starts_with("clap")) {
                return None;
            }
            let at = t.match_indices("name").find(|(i, _)| {
                let before = t[..*i].trim_end();
                (before.ends_with('(') || before.ends_with(','))
                    && t[i + 4..].trim_start().starts_with('=')
            })?;
            let rest = t[at.0 + 4..].trim_start().strip_prefix('=')?.trim_start();
            let rest = rest.strip_prefix('"')?;
            rest.split('"').next().map(str::to_string)
        })
    }
}

/// Extracts items, imports and clap types, and returns ranges of test-only code.
pub fn extract(masked: &Masked) -> (FileFacts, Vec<(usize, usize)>) {
    let mut p = Parser {
        toks: tokenize(&masked.code),
        masked,
        facts: FileFacts::default(),
        test_ranges: Vec::new(),
    };
    let end = p.toks.len();
    p.items(0, end, None, true);
    (p.facts, p.test_ranges)
}

impl Parser<'_> {
    fn word(&self, i: usize) -> &str {
        match self.toks.get(i) {
            Some(t) if t.kind == Kind::Ident => &self.masked.code[t.start..t.end],
            _ => "",
        }
    }

    fn punct(&self, i: usize) -> u8 {
        match self.toks.get(i).map(|t| t.kind) {
            Some(Kind::Punct(c)) => c,
            _ => 0,
        }
    }

    fn close(&self, open: usize) -> usize {
        let mut depth = 0usize;
        for i in open..self.toks.len() {
            match self.punct(i) {
                b'(' | b'[' | b'{' => depth += 1,
                b')' | b']' | b'}' => {
                    depth = depth.saturating_sub(1);
                    if depth == 0 {
                        return i;
                    }
                }
                _ => {}
            }
        }
        self.toks.len().saturating_sub(1)
    }

    fn attrs(&self, i: &mut usize) -> Attrs {
        let mut a = Attrs::default();
        while self.punct(*i) == b'#' {
            let open = if self.punct(*i + 1) == b'!' {
                *i + 2
            } else {
                *i + 1
            };
            if self.punct(open) != b'[' {
                break;
            }
            let close = self.close(open);
            let (s, e) = (self.toks[open].end, self.toks[close].start);
            a.bodies.push(self.masked.text[s..e.max(s)].to_string());
            *i = close + 1;
        }
        a
    }

    /// First `{` or `;` at bracket depth 0 from `i`.
    fn body_or_semi(&self, mut i: usize, end: usize) -> usize {
        while i < end {
            match self.punct(i) {
                b'{' | b';' => return i,
                b'(' | b'[' => i = self.close(i),
                _ => {}
            }
            i += 1;
        }
        end
    }

    fn items(&mut self, mut i: usize, end: usize, owner: Option<&str>, public_scope: bool) {
        while i < end {
            let item_start = i;
            let attrs = self.attrs(&mut i);
            let mut public = false;
            if self.word(i) == "pub" {
                i += 1;
                if self.punct(i) == b'(' {
                    i = self.close(i) + 1;
                } else {
                    public = true;
                }
            }
            while matches!(self.word(i), "default" | "async" | "unsafe" | "extern")
                || (self.word(i) == "const"
                    && matches!(self.word(i + 1), "fn" | "unsafe" | "async" | "extern"))
            {
                if self.word(i) == "extern" && self.word(i + 1) == "crate" {
                    break;
                }
                i += 1;
                while self.punct(i) == b'"' {
                    i += 1;
                }
            }
            let kw = self.word(i).to_string();
            let name = self.word(i + 1).to_string();
            let next = match kw.as_str() {
                "fn" | "struct" | "enum" | "union" | "trait" | "type" | "static" | "const"
                | "mod" => {
                    self.named_item(&kw, name, i, end, &attrs, public && public_scope, owner)
                }
                "macro_rules" => {
                    let open = self.body_or_semi(i, end);
                    let macro_name = self.word(i + 2).to_string();
                    if attrs.any(|b| b.trim_start().starts_with("macro_export")) {
                        self.symbol(macro_name, "macro", i, None);
                    }
                    self.close(open) + 1
                }
                "impl" => {
                    let open = self.body_or_semi(i, end);
                    let (ty, is_trait) = self.impl_target(i + 1, open);
                    if self.punct(open) == b'{' {
                        let close = self.close(open);
                        // Trait impl methods are not a type's own API surface.
                        if !attrs.is_test() && !is_trait {
                            self.items(open + 1, close, Some(&ty), true);
                        }
                        close + 1
                    } else {
                        open + 1
                    }
                }
                "use" => {
                    let semi = self.body_until(i, end, b';');
                    if !attrs.is_test() {
                        let line = line_of(&self.masked.code, self.toks[i].start);
                        self.use_tree(i + 1, semi, String::new(), line);
                    }
                    semi + 1
                }
                _ => {
                    // Macro invocation or stray token: step over any bracketed group.
                    if matches!(self.punct(i), b'{' | b'(' | b'[') {
                        self.close(i) + 1
                    } else {
                        i + 1
                    }
                }
            };
            let next = next.max(item_start + 1);
            if attrs.is_test() {
                let from = self.toks[item_start].start;
                let to = self.toks[(next - 1).min(self.toks.len() - 1)].end;
                self.test_ranges.push((from, to));
            }
            i = next;
        }
    }

    fn body_until(&self, mut i: usize, end: usize, stop: u8) -> usize {
        while i < end && self.punct(i) != stop {
            i += 1;
        }
        i
    }

    #[allow(clippy::too_many_arguments)]
    fn named_item(
        &mut self,
        kw: &str,
        name: String,
        i: usize,
        end: usize,
        attrs: &Attrs,
        public: bool,
        owner: Option<&str>,
    ) -> usize {
        // `const` / `static` values and type aliases may contain braces before the `;`.
        let open = if matches!(kw, "const" | "static" | "type") {
            let mut j = i;
            while j < end && self.punct(j) != b';' {
                if matches!(self.punct(j), b'{' | b'(' | b'[') {
                    j = self.close(j);
                }
                j += 1;
            }
            j
        } else {
            self.body_or_semi(i + 1, end)
        };
        let has_body = self.punct(open) == b'{';
        let next = if has_body {
            self.close(open) + 1
        } else {
            open + 1
        };
        let test = attrs.is_test();
        if test {
            return next;
        }
        if public && !name.is_empty() && name != "_" && kw != "mod" {
            self.symbol(
                name.clone(),
                if owner.is_some() { "method" } else { kw },
                i,
                owner,
            );
        }
        self.facts.local_names.insert(name.clone());
        match kw {
            "mod" if has_body => self.items(open + 1, next - 1, None, public),
            "struct" | "enum"
                if has_body
                    && ["Subcommand", "Parser", "Args"]
                        .iter()
                        .any(|d| attrs.derives(d)) =>
            {
                self.clap_type(kw, name, attrs, open, next - 1);
            }
            _ => {}
        }
        next
    }

    fn symbol(&mut self, name: String, kind: &str, i: usize, owner: Option<&str>) {
        let line = line_of(&self.masked.code, self.toks[i].start);
        self.facts.symbols.push(SymbolDef {
            name: match owner {
                Some(o) => format!("{o}::{name}"),
                None => name,
            },
            kind: kind.to_string(),
            line,
        });
    }

    /// The implementing type's name, and whether this is a trait impl.
    fn impl_target(&self, mut i: usize, end: usize) -> (String, bool) {
        if self.punct(i) == b'<' {
            i = self.skip_angles(i, end);
        }
        let mut last = String::new();
        let mut is_trait = false;
        while i < end {
            match self.word(i) {
                "for" => {
                    is_trait = true;
                    last.clear();
                }
                "where" => break,
                "" => {
                    if self.punct(i) == b'<' {
                        i = self.skip_angles(i, end);
                        continue;
                    }
                }
                "dyn" | "mut" => {}
                w => last = w.to_string(),
            }
            i += 1;
        }
        (last, is_trait)
    }

    fn skip_angles(&self, mut i: usize, end: usize) -> usize {
        let mut depth = 0i32;
        while i < end {
            match self.punct(i) {
                b'<' => depth += 1,
                b'>' if self.punct(i.wrapping_sub(1)) != b'-' => {
                    depth -= 1;
                    if depth == 0 {
                        return i + 1;
                    }
                }
                _ => {}
            }
            i += 1;
        }
        end
    }

    fn use_tree(&mut self, mut i: usize, end: usize, prefix: String, line: usize) {
        let mut path = prefix;
        while i < end {
            match self.punct(i) {
                b':' => i += 1,
                b'*' => {
                    self.push_import(&path, "*", None, line);
                    return;
                }
                b'{' => {
                    let close = self.close(i).min(end);
                    let mut from = i + 1;
                    let mut j = i + 1;
                    while j <= close {
                        match self.punct(j) {
                            b'{' => j = self.close(j),
                            b',' => {
                                self.use_tree(from, j, path.clone(), line);
                                from = j + 1;
                            }
                            _ if j == close => self.use_tree(from, j, path.clone(), line),
                            _ => {}
                        }
                        j += 1;
                    }
                    return;
                }
                _ => {
                    let w = self.word(i).to_string();
                    if w.is_empty() {
                        return;
                    }
                    if self.punct(i + 1) == b':' && i + 1 < end {
                        if !path.is_empty() {
                            path.push_str("::");
                        }
                        path.push_str(&w);
                    } else {
                        let alias = (self.word(i + 1) == "as" && i + 2 < end)
                            .then(|| self.word(i + 2).to_string());
                        self.push_import(&path, &w, alias, line);
                        return;
                    }
                }
            }
            i += 1;
        }
    }

    fn push_import(&mut self, path: &str, name: &str, alias: Option<String>, line: usize) {
        // `use a::b::{self}` names `b` itself.
        let (path, name) = if name == "self" {
            match path.rsplit_once("::") {
                Some((p, n)) => (p.to_string(), n.to_string()),
                None => (String::new(), path.to_string()),
            }
        } else {
            (path.to_string(), name.to_string())
        };
        if name.is_empty() {
            return;
        }
        self.facts.imports.push(Import {
            local: alias.unwrap_or_else(|| name.clone()),
            source: path,
            name,
            line,
        });
    }

    fn clap_type(&mut self, kw: &str, name: String, attrs: &Attrs, open: usize, close: usize) {
        let mut ty = ClapType {
            name,
            is_parser: attrs.derives("Parser"),
            is_enum: kw == "enum",
            command_name: attrs.clap_name(),
            ..Default::default()
        };
        if kw == "struct" {
            ty.nested = self.subcommand_fields(open + 1, close);
        } else {
            let mut i = open + 1;
            while i < close {
                let a = self.attrs(&mut i);
                let variant = self.word(i).to_string();
                if variant.is_empty() {
                    i += 1;
                    continue;
                }
                let line = line_of(&self.masked.code, self.toks[i].start);
                let mut nested = Vec::new();
                let mut next = i + 1;
                match self.punct(i + 1) {
                    b'(' => {
                        let c = self.close(i + 1);
                        nested.extend(self.last_type_word(i + 2, c));
                        next = c + 1;
                    }
                    b'{' => {
                        let c = self.close(i + 1);
                        nested = self.subcommand_fields(i + 2, c);
                        next = c + 1;
                    }
                    _ => {}
                }
                if !a.clap_flag("skip") && !a.clap_flag("external_subcommand") {
                    ty.variants.push(ClapVariant {
                        command: a.clap_name().unwrap_or_else(|| kebab(&variant)),
                        line,
                        nested,
                        flatten: a.clap_flag("flatten"),
                    });
                }
                while next < close && self.punct(next) != b',' {
                    next += 1;
                }
                i = next + 1;
            }
        }
        self.facts.clap_types.push(ty);
    }

    fn last_type_word(&self, from: usize, to: usize) -> Option<String> {
        (from..to)
            .map(|i| self.word(i))
            .rfind(|w| !w.is_empty())
            .map(str::to_string)
    }

    fn subcommand_fields(&self, mut i: usize, close: usize) -> Vec<String> {
        let mut out = Vec::new();
        while i < close {
            let a = self.attrs(&mut i);
            let mut j = i;
            let mut angle = 0i32;
            while j < close {
                match self.punct(j) {
                    b'(' | b'[' | b'{' => j = self.close(j),
                    b'<' => angle += 1,
                    b'>' => angle -= 1,
                    b',' if angle <= 0 => break,
                    _ => {}
                }
                j += 1;
            }
            if a.clap_flag("subcommand") || a.clap_flag("flatten") {
                out.extend(self.last_type_word(i, j));
            }
            i = j + 1;
        }
        out
    }
}

/// `NoemaRecall` → `noema-recall`, matching clap's default command naming.
pub fn kebab(name: &str) -> String {
    let chars: Vec<char> = name.chars().collect();
    let mut out = String::with_capacity(name.len() + 4);
    for (i, c) in chars.iter().enumerate() {
        if *c == '_' {
            out.push('-');
            continue;
        }
        let boundary = c.is_uppercase()
            && i > 0
            && chars[i - 1] != '_'
            && (!chars[i - 1].is_uppercase() || chars.get(i + 1).is_some_and(|n| n.is_lowercase()));
        if boundary {
            out.push('-');
        }
        out.extend(c.to_lowercase());
    }
    out
}

/// Every `a::b::C` path expression in code, as segments.
pub fn path_expressions(code: &str) -> Vec<Vec<&str>> {
    let toks = tokenize(code);
    let mut out = Vec::new();
    let mut i = 0;
    let p = |i: usize| match toks.get(i).map(|t| t.kind) {
        Some(Kind::Punct(c)) => c,
        _ => 0,
    };
    while i < toks.len() {
        if toks[i].kind != Kind::Ident {
            i += 1;
            continue;
        }
        let mut segs = vec![&code[toks[i].start..toks[i].end]];
        while p(i + 1) == b':'
            && p(i + 2) == b':'
            && toks.get(i + 3).is_some_and(|t| t.kind == Kind::Ident)
        {
            i += 3;
            segs.push(&code[toks[i].start..toks[i].end]);
        }
        if segs.len() > 1 {
            out.push(segs);
        }
        i += 1;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::super::lexer::mask;
    use super::*;

    fn facts(src: &str) -> FileFacts {
        extract(&mask("Rust", src)).0
    }

    #[test]
    fn items_visibility_methods_and_tests() {
        let f = facts(
            r#"
            pub struct Store<T> { pub a: u8 }
            pub(crate) fn hidden() {}
            impl<T: Clone> Store<T> { pub fn open(&self) -> u8 { 0 } fn secret() {} }
            impl<T> Clone for Store<T> { fn clone(&self) -> Self { todo!() } }
            pub const fn k() -> u8 { 1 }
            pub const LIMIT: usize = { 3 };
            pub async unsafe extern "C" fn ffi() {}
            #[cfg(test)] mod tests { pub fn helper() {} }
            mod private { pub fn inner() {} }
            pub mod open { pub fn visible() {} }
            "#,
        );
        let names: Vec<&str> = f.symbols.iter().map(|s| s.name.as_str()).collect();
        assert_eq!(
            names,
            ["Store", "Store::open", "k", "LIMIT", "ffi", "visible"]
        );
    }

    #[test]
    fn use_trees_expand() {
        let f = facts("use a::{b::{C, D as E}, f::*, self}; pub use crate::x::Y;");
        let got: Vec<(String, String, String)> = f
            .imports
            .iter()
            .map(|i| (i.source.clone(), i.name.clone(), i.local.clone()))
            .collect();
        let s = |a: &str, b: &str, c: &str| (a.to_string(), b.to_string(), c.to_string());
        assert_eq!(
            got,
            [
                s("a::b", "C", "C"),
                s("a::b", "D", "E"),
                s("a::f", "*", "*"),
                s("", "a", "a"),
                s("crate::x", "Y", "Y")
            ]
        );
    }

    #[test]
    fn clap_variants_with_fields_attributes_and_nesting() {
        let f = facts(
            r#"
            #[derive(Parser)] #[command(name = "tool", version)] pub struct Cli { #[command(subcommand)] pub command: Option<Cmd> }
            #[derive(Debug, Subcommand)] pub enum Cmd {
                /// Doc
                NoemaRecall { #[arg(long)] limit: usize, q: Vec<String> },
                #[command(name = "kg", alias = "graph")] Graph(GraphArgs),
                Wiki { #[command(subcommand)] command: WikiCmd },
                Plain,
            }"#,
        );
        assert_eq!(f.clap_types[0].command_name.as_deref(), Some("tool"));
        assert_eq!(f.clap_types[0].nested, ["Cmd"]);
        let v = &f.clap_types[1].variants;
        let names: Vec<&str> = v.iter().map(|v| v.command.as_str()).collect();
        assert_eq!(names, ["noema-recall", "kg", "wiki", "plain"]);
        assert_eq!(v[2].nested, ["WikiCmd"]);
    }
}
