//! Cross-cutting concept detection from dependencies and identifier words.
//!
//! Words are whole identifier segments (`verifyJwt` → `verify`, `jwt`), so `author` never
//! counts as `auth` and prose never counts at all.

use std::collections::{BTreeMap, BTreeSet, HashMap};

struct Rule {
    concept: &'static str,
    /// A dependency on any of these is conclusive.
    deps: &'static [&'static str],
    /// Identifier words that count as evidence.
    words: &'static [&'static str],
}

const RULES: &[Rule] = &[
    Rule {
        concept: "authentication-security",
        deps: &[
            "jsonwebtoken",
            "argon2",
            "bcrypt",
            "oauth2",
            "openidconnect",
            "passport",
            "next-auth",
            "webauthn-rs",
            "pyjwt",
        ],
        words: &[
            "auth",
            "jwt",
            "oauth",
            "oidc",
            "mfa",
            "totp",
            "passkey",
            "webauthn",
            "password",
            "login",
            "logout",
            "credential",
            "credentials",
            "permission",
            "permissions",
        ],
    },
    Rule {
        concept: "storage-persistence",
        deps: &[
            "rusqlite",
            "sqlx",
            "diesel",
            "sea-orm",
            "postgres",
            "tokio-postgres",
            "redis",
            "mongodb",
            "prisma",
            "@prisma/client",
            "typeorm",
            "sqlalchemy",
            "better-sqlite3",
            "pg",
            "rocksdb",
            "sled",
        ],
        words: &[
            "sqlite",
            "postgres",
            "migration",
            "migrations",
            "persistence",
            "backup",
            "transaction",
            "blob",
            "s3",
        ],
    },
    Rule {
        concept: "http-rest-api",
        deps: &[
            "axum",
            "actix-web",
            "rocket",
            "warp",
            "hyper",
            "express",
            "fastify",
            "hono",
            "koa",
            "flask",
            "fastapi",
            "django",
        ],
        words: &["router", "endpoint", "openapi", "middleware", "statuscode"],
    },
    Rule {
        concept: "realtime-collaboration",
        deps: &[
            "yrs",
            "yjs",
            "tokio-tungstenite",
            "tungstenite",
            "automerge",
            "socket.io",
            "ws",
        ],
        words: &[
            "crdt",
            "websocket",
            "presence",
            "collab",
            "awareness",
            "lamport",
            "tombstone",
        ],
    },
    Rule {
        concept: "ai-rag-memory",
        deps: &[
            "noema-core",
            "openai",
            "@anthropic-ai/sdk",
            "anthropic",
            "langchain",
            "async-openai",
        ],
        words: &[
            "llm",
            "rag",
            "embedding",
            "embeddings",
            "recall",
            "noema",
            "hippocampus",
            "cortex",
            "prompt",
            "bm25",
            "rrf",
        ],
    },
    Rule {
        concept: "mcp-agent-protocol",
        deps: &["rmcp", "@modelcontextprotocol/sdk", "mcp"],
        words: &["mcp", "jsonrpc"],
    },
    Rule {
        concept: "cli-tooling",
        deps: &[
            "clap",
            "structopt",
            "argh",
            "commander",
            "yargs",
            "click",
            "typer",
        ],
        words: &["subcommand", "argparse"],
    },
    Rule {
        concept: "ui-rendering",
        deps: &[
            "wgpu",
            "winit",
            "react",
            "vue",
            "svelte",
            "egui",
            "iced",
            "gpui",
            "skia-safe",
            "jian-ui",
            "jian-kit",
            "jian-render",
        ],
        words: &[
            "wgpu",
            "shader",
            "viewport",
            "painter",
            "canvas",
            "swapchain",
            "webgpu",
            "webgl",
        ],
    },
    Rule {
        concept: "document-codecs",
        deps: &[
            "quick-xml",
            "calamine",
            "docx-rs",
            "pulldown-cmark",
            "comrak",
            "krilla",
            "lopdf",
        ],
        words: &[
            "docx", "xlsx", "pptx", "ooxml", "xmind", "mermaid", "markdown", "epub",
        ],
    },
];

/// Identifier words of one module and how often each appears.
#[derive(Debug, Clone, Default)]
pub struct WordCounts(HashMap<String, usize>);

fn vocabulary() -> &'static BTreeSet<&'static str> {
    static V: std::sync::OnceLock<BTreeSet<&'static str>> = std::sync::OnceLock::new();
    V.get_or_init(|| RULES.iter().flat_map(|r| r.words.iter().copied()).collect())
}

impl WordCounts {
    /// Adds the identifier words of masked code.
    pub fn add(&mut self, code: &str) {
        let vocab = vocabulary();
        let mut word = String::new();
        let mut prev_lower = false;
        for c in code.chars().chain(std::iter::once(' ')) {
            let boundary = !c.is_ascii_alphanumeric() || (c.is_ascii_uppercase() && prev_lower);
            if boundary && !word.is_empty() {
                if vocab.contains(word.as_str()) {
                    *self.0.entry(word.clone()).or_insert(0) += 1;
                }
                word.clear();
            }
            if c.is_ascii_alphanumeric() {
                word.push(c.to_ascii_lowercase());
            }
            prev_lower = c.is_ascii_lowercase() || c.is_ascii_digit();
        }
    }
}

/// Concepts a module implements, each with the evidence that established it.
pub fn detect(
    deps: &BTreeSet<String>,
    words: &WordCounts,
    code_lines: usize,
) -> BTreeMap<String, String> {
    let mut out = BTreeMap::new();
    for rule in RULES {
        if let Some(dep) = rule.deps.iter().find(|d| deps.contains(**d)) {
            out.insert(rule.concept.to_string(), format!("depends on {dep}"));
            continue;
        }
        let mut hits: Vec<(&str, usize)> = rule
            .words
            .iter()
            .filter_map(|w| words.0.get(*w).map(|n| (*w, *n)))
            .collect();
        hits.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(b.0)));
        let total: usize = hits.iter().map(|h| h.1).sum();
        // Incidental mentions in a large module are not an implementation of the concept.
        if total >= 6.max(code_lines / 150) && (hits.len() >= 2 || total >= 20) {
            let top: Vec<&str> = hits.iter().take(3).map(|h| h.0).collect();
            out.insert(rule.concept.to_string(), format!("uses {}", top.join(", ")));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn whole_words_only() {
        let mut w = WordCounts::default();
        w.add(&"author fragment storage httpClient authority dragRag ".repeat(10));
        assert!(!w.0.contains_key("auth"));
        assert_eq!(w.0.get("rag"), Some(&10));
        let found = detect(&BTreeSet::new(), &w, 100);
        assert!(!found.contains_key("authentication-security"));
        let mut a = WordCounts::default();
        a.add(&"verifyJwt login_user ".repeat(4));
        assert!(detect(&BTreeSet::new(), &a, 100).contains_key("authentication-security"));
    }
}
