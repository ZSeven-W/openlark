//! Runtime surfaces: HTTP routes, MCP tools, SQL tables, environment variables, CLI commands.

use std::collections::BTreeSet;
use std::sync::OnceLock;

use regex::Regex;

use super::lexer::{is_code, line_of, matching_close, Masked};
use super::{FileFacts, Named, Route};

macro_rules! re {
    ($pat:expr) => {{
        static RE: OnceLock<Regex> = OnceLock::new();
        RE.get_or_init(|| Regex::new($pat).expect("valid pattern"))
    }};
}

pub fn extract(lang: &str, m: &Masked, f: &mut FileFacts) {
    match lang {
        "Rust" => {
            rust_routes(m, f);
            mcp_tools(m, f);
            env(
                m,
                f,
                re!(
                    r#"\b(?:env::(?:var|var_os)|option_env!|env!|\w*env\w*)\s*\(\s*"([A-Z][A-Z0-9_]{2,})""#
                ),
            );
            clap_env(m, f);
        }
        "TypeScript" | "TSX" | "JavaScript" | "JSX" | "ArkTS" => {
            script_routes(m, f);
            mcp_tools(m, f);
            env(
                m,
                f,
                re!(
                    r#"\b(?:process\.env|import\.meta\.env|Bun\.env)(?:\.|\[\s*["'])([A-Z][A-Z0-9_]{2,})"#
                ),
            );
            env(
                m,
                f,
                re!(r#"\bDeno\.env\.get\(\s*["']([A-Z][A-Z0-9_]{2,})"#),
            );
            commands(m, f, re!(r#"\.command\(\s*["']([a-z][\w:-]*)"#));
        }
        "Python" => {
            python_routes(m, f);
            mcp_tools(m, f);
            env(
                m,
                f,
                re!(r#"\bos\.(?:getenv\(|environ(?:\.get\(|\[))\s*["']([A-Z][A-Z0-9_]{2,})"#),
            );
            commands(m, f, re!(r#"\.add_parser\(\s*["']([a-z][\w:-]*)"#));
        }
        "Go" => {
            go_routes(m, f);
            mcp_tools(m, f);
            env(
                m,
                f,
                re!(r#"\bos\.(?:Getenv|LookupEnv)\(\s*"([A-Z][A-Z0-9_]{2,})""#),
            );
            commands(m, f, re!(r#"\bUse:\s*"([a-z][\w:-]*)"#));
        }
        _ => {}
    }
    tables(lang, m, f);
}

fn named(list: &mut Vec<Named>, name: &str, line: usize) {
    if !list.iter().any(|n| n.name == name) {
        list.push(Named {
            name: name.to_string(),
            line,
        });
    }
}

fn env(m: &Masked, f: &mut FileFacts, re: &Regex) {
    for c in re.captures_iter(&m.text) {
        let at = c.get(0).unwrap().start();
        let name = &c[1];
        // `.env("K", v)` on a child process writes the variable instead of reading it.
        let writes = at > 0
            && m.code.as_bytes()[at - 1] == b'.'
            && re!(r"^(?:env|env_remove|set_env)\s*\(").is_match(&c[0]);
        if is_code(m, at) && !writes && !name.starts_with("CARGO_") {
            named(&mut f.env_vars, name, line_of(&m.code, at));
        }
    }
}

/// `#[arg(long, env = "NAME")]`.
fn clap_env(m: &Masked, f: &mut FileFacts) {
    for a in re!(r"#\[\s*(?:arg|clap)\s*\(").find_iter(&m.code) {
        let close = matching_close(&m.code, a.start() + 1);
        if let Some(c) =
            re!(r#"\benv\s*=\s*"([A-Z][A-Z0-9_]{2,})""#).captures(&m.text[a.start()..close])
        {
            named(&mut f.env_vars, &c[1], line_of(&m.code, a.start()));
        }
    }
}

fn commands(m: &Masked, f: &mut FileFacts, re: &Regex) {
    for c in re.captures_iter(&m.text) {
        let at = c.get(0).unwrap().start();
        if is_code(m, at) {
            named(&mut f.cli_commands, &c[1], line_of(&m.code, at));
        }
    }
}

fn add_route(f: &mut FileFacts, path: &str, methods: BTreeSet<String>, line: usize) {
    match f.routes.iter_mut().find(|r| r.path == path) {
        Some(r) => r.methods.extend(methods),
        None => f.routes.push(Route {
            path: path.to_string(),
            methods,
            line,
        }),
    }
}

fn join_path(prefix: &str, path: &str) -> String {
    let p = prefix.trim_end_matches('/');
    if path == "/" && !p.is_empty() {
        p.to_string()
    } else {
        format!("{p}{path}")
    }
}

/// axum `.route("/x", get(h).post(h2))` with `.nest("/prefix", router_fn())` prefixes, plus
/// actix/rocket `#[get("/x")]` attributes.
fn rust_routes(m: &Masked, f: &mut FileFacts) {
    let mut prefixes: Vec<(usize, usize, String)> = Vec::new();
    for c in re!(r#"\.nest\s*\(\s*"(/[^"]*)"\s*,\s*(?:self::)?([a-z_]\w*)"#).captures_iter(&m.text)
    {
        if !is_code(m, c.get(0).unwrap().start()) {
            continue;
        }
        if let Some((from, to)) = binding_body(&m.code, &c[2]) {
            prefixes.push((from, to, c[1].to_string()));
        }
    }
    let full = |path: &str, at: usize| {
        // Walk outward so nested routers accumulate every enclosing prefix.
        let mut out = path.to_string();
        let mut around: Vec<_> = prefixes
            .iter()
            .filter(|(a, b, _)| *a <= at && at < *b)
            .collect();
        around.sort_by_key(|(a, b, _)| b - a);
        for (_, _, p) in around {
            out = join_path(p, &out);
        }
        out
    };
    for c in re!(r#"\.route(?:_service)?\s*\(\s*"(/[^"]*)"\s*,"#).captures_iter(&m.text) {
        let whole = c.get(0).unwrap();
        if !is_code(m, whole.start()) {
            continue;
        }
        let open = whole.start() + m.code[whole.start()..].find('(').unwrap_or(0);
        let close = matching_close(&m.code, open);
        let methods = chained_methods(&m.code[whole.end()..close.max(whole.end())]);
        let line = line_of(&m.code, whole.start());
        add_route(f, &full(&c[1], whole.start()), methods, line);
    }
    for c in
        re!(r#"#\[\s*(get|post|put|patch|delete|head)\s*\(\s*"(/[^"]*)""#).captures_iter(&m.text)
    {
        let at = c.get(0).unwrap().start();
        if is_code(m, at) {
            let methods = BTreeSet::from([c[1].to_ascii_uppercase()]);
            add_route(f, &c[2], methods, line_of(&m.code, at));
        }
    }
}

/// Method routers at the top level of a handler expression: `get(a).post(b)`.
fn chained_methods(args: &str) -> BTreeSet<String> {
    let mut out = BTreeSet::new();
    let mut depth = 0i32;
    let bytes = args.as_bytes();
    let mut word = 0;
    for (i, b) in bytes.iter().enumerate() {
        match b {
            b'(' => {
                if depth == 0 {
                    let w = args[word..i].trim().rsplit("::").next().unwrap_or("");
                    if matches!(
                        w,
                        "get" | "post" | "put" | "patch" | "delete" | "head" | "options" | "any"
                    ) {
                        out.insert(w.to_ascii_uppercase());
                    }
                }
                depth += 1;
            }
            b')' => depth -= 1,
            b'.' | b',' => word = i + 1,
            _ => {}
        }
    }
    out
}

/// Byte range of `fn name(…) { … }` or `let name = …;`.
fn binding_body(code: &str, name: &str) -> Option<(usize, usize)> {
    let func = Regex::new(&format!(r"\bfn\s+{name}\b")).ok()?;
    if let Some(mt) = func.find(code) {
        let open = mt.end() + code[mt.end()..].find('{')?;
        return Some((open, matching_close(code, open)));
    }
    let bind = Regex::new(&format!(r"\blet\s+(?:mut\s+)?{name}\b")).ok()?;
    let mt = bind.find(code)?;
    let mut depth = 0i32;
    for (i, b) in code.as_bytes().iter().enumerate().skip(mt.end()) {
        match b {
            b'(' | b'{' | b'[' => depth += 1,
            b')' | b'}' | b']' => depth -= 1,
            b';' if depth <= 0 => return Some((mt.start(), i)),
            _ => {}
        }
    }
    None
}

fn script_routes(m: &Masked, f: &mut FileFacts) {
    let re = re!(
        r#"\b(?:app|router|server|fastify|api|routes?|hono)\.(get|post|put|patch|delete|head|options|all)\s*\(\s*["'`](/[^"'`\s$]*)["'`]"#
    );
    for c in re.captures_iter(&m.text) {
        let at = c.get(0).unwrap().start();
        // A route registration takes a handler; `api.get("/x")` alone is a client call.
        let end = c.get(0).unwrap().end();
        let has_handler = m.code[end..].trim_start().starts_with(',');
        if is_code(m, at) && has_handler {
            let methods = BTreeSet::from([c[1].to_ascii_uppercase()]);
            add_route(f, &c[2], methods, line_of(&m.code, at));
        }
    }
}

fn python_routes(m: &Masked, f: &mut FileFacts) {
    let re = re!(
        r#"(?m)^[ \t]*@\w+\.(route|get|post|put|patch|delete|websocket)\s*\(\s*["'](/[^"']*)["']([^\n]*)"#
    );
    for c in re.captures_iter(&m.text) {
        let at = c.get(2).unwrap().start();
        let mut methods = BTreeSet::new();
        if &c[1] == "route" {
            for v in re!(r#"["'](GET|POST|PUT|PATCH|DELETE)["']"#).captures_iter(&c[3]) {
                methods.insert(v[1].to_string());
            }
            if methods.is_empty() {
                methods.insert("GET".to_string());
            }
        } else {
            methods.insert(c[1].to_ascii_uppercase());
        }
        add_route(f, &c[2], methods, line_of(&m.code, at));
    }
}

fn go_routes(m: &Masked, f: &mut FileFacts) {
    let re = re!(
        r#"\.(HandleFunc|Handle|GET|POST|PUT|PATCH|DELETE|Get|Post|Put|Patch|Delete)\s*\(\s*"(?:([A-Z]+)\s+)?(/[^"]*)"\s*,"#
    );
    for c in re.captures_iter(&m.text) {
        let at = c.get(0).unwrap().start();
        if !is_code(m, at) {
            continue;
        }
        let mut methods = BTreeSet::new();
        if let Some(v) = c.get(2) {
            methods.insert(v.as_str().to_string());
        } else if !c[1].starts_with("Handle") {
            methods.insert(c[1].to_ascii_uppercase());
        }
        add_route(f, &c[3], methods, line_of(&m.code, at));
    }
}

/// Tool declarations: an object literal with both `name` and `inputSchema`, or an SDK call.
fn mcp_tools(m: &Masked, f: &mut FileFacts) {
    for c in re!(r#"["']?\bname["']?\s*:\s*["']([A-Za-z][\w./-]{1,63})["']"#).captures_iter(&m.text)
    {
        let at = c.get(1).unwrap().start();
        let Some(open) = enclosing_brace(&m.code, c.get(0).unwrap().start()) else {
            continue;
        };
        let close = matching_close(&m.code, open);
        if own_level(&m.code, &m.text, open, close)
            .is_some_and(|t| re!(r"\b(?:inputSchema|input_schema)\b").is_match(&t))
        {
            named(&mut f.mcp_tools, &c[1], line_of(&m.code, at));
        }
    }
    for c in re!(r#"\.(?:tool|registerTool)\s*\(\s*["']([A-Za-z][\w./-]{1,63})["']\s*,"#)
        .captures_iter(&m.text)
    {
        let at = c.get(0).unwrap().start();
        if is_code(m, at) {
            named(&mut f.mcp_tools, &c[1], line_of(&m.code, at));
        }
    }
    for c in re!(
        r"(?m)^[ \t]*@\w*mcp\w*\.tool\b[^\n]*\n(?:[ \t]*@[^\n]*\n)*[ \t]*(?:async\s+)?def\s+(\w+)"
    )
    .captures_iter(&m.code)
    {
        named(
            &mut f.mcp_tools,
            &c[1],
            line_of(&m.code, c.get(1).unwrap().start()),
        );
    }
}

fn enclosing_brace(code: &str, at: usize) -> Option<usize> {
    let mut depth = 0i32;
    for i in (0..at).rev() {
        match code.as_bytes()[i] {
            b'}' | b')' | b']' => depth += 1,
            b'{' if depth == 0 => return Some(i),
            b'(' | b'[' if depth == 0 => return None,
            b'{' | b'(' | b'[' => depth -= 1,
            _ => {}
        }
    }
    None
}

/// Text of one brace group with nested groups removed.
fn own_level(code: &str, text: &str, open: usize, close: usize) -> Option<String> {
    let mut out = Vec::new();
    let mut depth = 0i32;
    for i in open..close {
        match code.as_bytes()[i] {
            b'{' | b'(' | b'[' => depth += 1,
            b'}' | b')' | b']' => depth -= 1,
            _ => {
                if depth == 1 {
                    out.push(text.as_bytes()[i]);
                }
            }
        }
    }
    String::from_utf8(out).ok()
}

/// `CREATE TABLE` statements in SQL files or string literals, following `RENAME TO`.
fn tables(lang: &str, m: &Masked, f: &mut FileFacts) {
    let sql = lang == "SQL";
    if !sql && !super::is_code_language(lang) || lang == "Shell" {
        return;
    }
    let create = re!(
        r#"(?i)\bCREATE\s+(?:UNLOGGED\s+|VIRTUAL\s+)?TABLE\s+(?:IF\s+NOT\s+EXISTS\s+)?(?:\w+\.)?\\?["`\[]?([A-Za-z_]\w*)\\?["`\]]?\s*(?:\(|USING\b|AS\b)"#
    );
    for c in create.captures_iter(&m.text) {
        let at = c.get(0).unwrap().start();
        if sql || !is_code(m, at) {
            named(&mut f.tables, &c[1], line_of(&m.code, at));
        }
    }
    let rename = re!(r"(?i)\bALTER\s+TABLE\s+(\w+)\s+RENAME\s+TO\s+(\w+)");
    for c in rename.captures_iter(&m.text) {
        if let Some(i) = f.tables.iter().position(|t| t.name == c[1]) {
            let old = f.tables.remove(i);
            named(&mut f.tables, &c[2], old.line);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::analyze_file;

    #[test]
    fn axum_routes_methods_nesting_and_noise() {
        let f = analyze_file(
            "Rust",
            r#"
// .route("/commented", get(x))
fn app() -> Router { Router::new().route("/a", get(h).post(|q| async { q.delete(1) })).nest("/api", api_routes()) }
fn api_routes() -> Router { Router::new().route("/items/{id}", axum::routing::delete(rm)).route("/", get(ix)) }
#[test] fn t() { Router::new().route("/test-only", get(h)); }
"#,
        );
        let got: Vec<String> = f
            .routes
            .iter()
            .map(|r| {
                format!(
                    "{} {}",
                    r.methods.iter().cloned().collect::<Vec<_>>().join(","),
                    r.path
                )
            })
            .collect();
        assert_eq!(got, ["GET,POST /a", "DELETE /api/items/{id}", "GET /api"]);
    }

    #[test]
    fn tools_need_a_schema_and_tables_need_sql() {
        let f = analyze_file(
            "Rust",
            r#"
fn tools() { json!([{ "name": "doc_read", "description": "d", "inputSchema": { "properties": { "name": "x_y" } } }]); }
fn call() { json!({ "name": "not_a_tool", "arguments": {} }); }
fn db() { c.execute("CREATE TABLE IF NOT EXISTS users_new (id INT); ALTER TABLE users_new RENAME TO users;"); } // CREATE TABLE ghost (x)
fn e() { std::env::var("APP_HOME"); env_flag("APP_DEBUG"); cmd.env("CHILD_ONLY", "1"); }
struct A { #[arg(long, env = "APP_TOKEN")] t: String }
"#,
        );
        let names = |v: &[super::Named]| v.iter().map(|n| n.name.clone()).collect::<Vec<_>>();
        assert_eq!(names(&f.mcp_tools), ["doc_read"]);
        assert_eq!(names(&f.tables), ["users"]);
        assert_eq!(names(&f.env_vars), ["APP_HOME", "APP_DEBUG", "APP_TOKEN"]);
    }

    #[test]
    fn script_client_calls_are_not_routes() {
        let f = analyze_file(
            "TypeScript",
            "app.get('/x', h); api.get('/client'); router.post(`/y`, h);",
        );
        let paths: Vec<&str> = f.routes.iter().map(|r| r.path.as_str()).collect();
        assert_eq!(paths, ["/x", "/y"]);
    }
}
