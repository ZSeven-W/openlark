use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};

use openlark_core::llm_wiki::{
    fingerprint_str, reverse_engineer_codebase, CodebaseFileInput, LlmWiki,
    ReverseCodebaseOptions,
};
use openlark_core::noema::{NoemaMemoryState, NoemaRememberRequest};
use serde_json::{json, Value};

use crate::cli::RemoteConnArgs;
use crate::error::{CliError, CliResult};
use crate::local::CommandOutput;
use crate::workspace_cmd::connect;

const DEFAULT_WIKI_DIR: &str = ".openlark-wiki";
const MAX_SCAN_FILE_BYTES: u64 = 256 * 1024;
const DEFAULT_MAX_FILES: usize = 400;

fn should_skip_dir(name: &str) -> bool {
    matches!(
        name,
        ".git"
            | "target"
            | "node_modules"
            | ".openlark-wiki"
            | "dist"
            | "build"
            | ".next"
            | ".nuxt"
            | ".venv"
            | "venv"
            | "__pycache__"
            | "vendor"
            | ".idea"
            | ".vscode"
            | ".turbo"
            | "coverage"
    )
}

fn should_skip_file(name: &str) -> bool {
    if matches!(
        name,
        "Cargo.lock" | "package-lock.json" | "pnpm-lock.yaml" | "yarn.lock" | ".DS_Store"
    ) {
        return true;
    }
    matches!(
        Path::new(name)
            .extension()
            .and_then(|e| e.to_str())
            .map(|s| s.to_ascii_lowercase())
            .as_deref(),
        Some(
            "png"
                | "jpg"
                | "jpeg"
                | "gif"
                | "webp"
                | "ico"
                | "pdf"
                | "wasm"
                | "zip"
                | "tar"
                | "gz"
                | "7z"
                | "o"
                | "a"
                | "so"
                | "dylib"
                | "dll"
                | "exe"
                | "bin"
                | "ttf"
                | "otf"
                | "woff"
                | "woff2"
                | "mp3"
                | "mp4"
                | "mov"
                | "sqlite"
                | "db"
        )
    )
}

fn walk_repo_files(
    root: &Path,
    cur: &Path,
    max_files: usize,
    out: &mut Vec<CodebaseFileInput>,
) -> CliResult<()> {
    if out.len() >= max_files {
        return Ok(());
    }
    let mut entries: Vec<fs::DirEntry> = fs::read_dir(cur)?.filter_map(Result::ok).collect();
    entries.sort_by_key(|e| e.file_name());

    for entry in entries {
        if out.len() >= max_files {
            break;
        }
        let path = entry.path();
        let file_type = match entry.file_type() {
            Ok(ft) => ft,
            Err(_) => continue,
        };
        if file_type.is_symlink() {
            continue;
        }
        let name = entry.file_name().to_string_lossy().into_owned();
        if file_type.is_dir() {
            if should_skip_dir(&name) {
                continue;
            }
            walk_repo_files(root, &path, max_files, out)?;
        } else if file_type.is_file() {
            if should_skip_file(&name) {
                continue;
            }
            let Ok(meta) = entry.metadata() else {
                continue;
            };
            if meta.len() > MAX_SCAN_FILE_BYTES {
                continue;
            }
            let Ok(bytes) = fs::read(&path) else {
                continue;
            };
            let Ok(text) = String::from_utf8(bytes) else {
                continue;
            };
            let rel = path
                .strip_prefix(root)
                .unwrap_or(&path)
                .to_string_lossy()
                .replace('\\', "/");
            out.push(CodebaseFileInput {
                rel_path: rel,
                content: text,
            });
        }
    }
    Ok(())
}

/// Deterministically scan UTF-8 source/config/doc files in `root` up to `max_files`.
pub fn scan_local_codebase(root: &Path, max_files: usize) -> CliResult<Vec<CodebaseFileInput>> {
    if !root.exists() {
        return Err(CliError::Message(format!(
            "repository path does not exist: {}",
            root.display()
        )));
    }
    if !root.is_dir() {
        return Err(CliError::Message(format!(
            "repository path is not a directory: {}",
            root.display()
        )));
    }
    let cap = max_files.max(1);
    let mut files = Vec::new();
    walk_repo_files(root, root, cap, &mut files)?;
    Ok(files)
}

fn resolve_wiki_dir(out_or_dir: Option<&Path>, repo: Option<&Path>) -> PathBuf {
    if let Some(d) = out_or_dir {
        return d.to_path_buf();
    }
    if let Some(r) = repo {
        return r.join(DEFAULT_WIKI_DIR);
    }
    PathBuf::from(DEFAULT_WIKI_DIR)
}

fn resolve_noema_path(wiki_dir: &Path, state_file: Option<&Path>) -> PathBuf {
    state_file
        .map(Path::to_path_buf)
        .unwrap_or_else(|| wiki_dir.join("noema.json"))
}

fn load_noema_state(path: &Path) -> CliResult<NoemaMemoryState> {
    if !path.exists() {
        return Ok(NoemaMemoryState {
            store_path: path.display().to_string(),
            ..Default::default()
        });
    }
    let raw = fs::read_to_string(path)?;
    Ok(serde_json::from_str(&raw)?)
}

fn load_wiki_dir(wiki_dir: &Path) -> CliResult<LlmWiki> {
    let wiki_json = wiki_dir.join("wiki.json");
    if !wiki_json.exists() {
        return Err(CliError::Message(format!(
            "wiki store not found at {} (run `openlark wiki reverse <repo>` first)",
            wiki_json.display()
        )));
    }
    let raw = fs::read_to_string(&wiki_json)?;
    Ok(serde_json::from_str(&raw)?)
}

fn write_wiki_dir(
    wiki_dir: &Path,
    wiki: &LlmWiki,
    noema_path: &Path,
    noema: &NoemaMemoryState,
) -> CliResult<()> {
    fs::create_dir_all(wiki_dir)?;
    fs::create_dir_all(wiki_dir.join("raw"))?;
    fs::create_dir_all(wiki_dir.join("graph"))?;

    fs::write(wiki_dir.join("SCHEMA.md"), &wiki.schema_markdown)?;
    fs::write(wiki_dir.join("index.md"), wiki.render_index_md())?;
    fs::write(wiki_dir.join("log.md"), wiki.render_log_md())?;
    fs::write(
        wiki_dir.join("raw/manifest.json"),
        serde_json::to_string_pretty(&wiki.sources)?,
    )?;
    fs::write(wiki_dir.join("wiki.json"), serde_json::to_string_pretty(wiki)?)?;
    fs::write(
        wiki_dir.join("graph/knowledge-graph.json"),
        serde_json::to_string_pretty(&wiki.knowledge_graph)?,
    )?;
    fs::write(
        wiki_dir.join("graph/knowledge-graph.mmd"),
        wiki.knowledge_graph.to_mermaid(80),
    )?;
    fs::write(
        wiki_dir.join("graph/knowledge-graph.dot"),
        wiki.knowledge_graph.to_dot(80),
    )?;
    fs::write(
        wiki_dir.join("graph/knowledge-graph.board.json"),
        serde_json::to_string_pretty(&wiki.knowledge_graph.to_whiteboard(0, 60))?,
    )?;
    fs::write(
        wiki_dir.join("graph/knowledge-graph.svg"),
        wiki.knowledge_graph.to_svg(60),
    )?;

    for page in &wiki.pages {
        let rel = format!("{}.md", page.slug.trim_matches('/'));
        let dest = wiki_dir.join(rel);
        if let Some(parent) = dest.parent() {
            fs::create_dir_all(parent)?;
        }
        fs::write(&dest, wiki.render_page_markdown(page))?;
    }

    if let Some(parent) = noema_path.parent().filter(|p| !p.as_os_str().is_empty()) {
        fs::create_dir_all(parent)?;
    }
    fs::write(noema_path, serde_json::to_string_pretty(noema)?)?;
    Ok(())
}

fn push_wiki_to_server(
    wiki: &LlmWiki,
    noema: &NoemaMemoryState,
    conn: &RemoteConnArgs,
    space_id: Option<u64>,
    space_name: Option<&str>,
) -> CliResult<Value> {
    let client = connect(conn)?;
    let target_space_id = match space_id {
        Some(id) => id,
        None => {
            let name = space_name
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .unwrap_or(&wiki.name);
            let created = client.create_wiki_space(name, &wiki.description)?;
            created.id
        }
    };

    let mut doc_ids = Vec::new();
    let mut publish_doc = |title: &str, markdown: &str| -> CliResult<u64> {
        let created = client.post_raw(
            &format!("/api/wiki/spaces/{target_space_id}/nodes"),
            &json!({ "title": title, "kind": "doc" }),
        )?;
        let doc_id = created["id"].as_u64().ok_or_else(|| {
            CliError::Message(format!("server response missing doc id for `{title}`"))
        })?;
        client.save_doc_content(doc_id, markdown)?;
        doc_ids.push(doc_id);
        Ok(doc_id)
    };

    publish_doc(&format!("{} — index.md", wiki.name), &wiki.render_index_md())?;
    publish_doc("SCHEMA.md", &wiki.schema_markdown)?;
    publish_doc("log.md", &wiki.render_log_md())?;
    for page in &wiki.pages {
        publish_doc(&page.title, &wiki.render_page_markdown(page))?;
    }

    let mut memories_submitted = 0usize;
    for mem in noema.active_memories() {
        let req = NoemaRememberRequest {
            text: mem.body.clone(),
            scope: mem.scope,
            kind: mem.kind,
            sensitivity: mem.sensitivity,
            tags: mem.tags.clone(),
            entities: mem.entities.clone(),
            source_doc_id: mem.source_doc_id,
            source_doc_title: mem.source_doc_title.clone(),
            wiki_space_id: Some(target_space_id),
            confidence: mem.confidence,
            importance: mem.importance,
        };
        if client.noema_remember(&req).is_ok() {
            memories_submitted += 1;
        }
    }
    for cand in noema.pending_candidates() {
        let req = NoemaRememberRequest {
            text: cand.body.clone(),
            scope: cand.scope,
            kind: cand.kind,
            sensitivity: cand.sensitivity,
            tags: cand.tags.clone(),
            entities: cand.entities.clone(),
            source_doc_id: cand.source_doc_id,
            source_doc_title: cand.source_doc_title.clone(),
            wiki_space_id: Some(target_space_id),
            confidence: cand.confidence,
            importance: cand.importance,
        };
        if client.noema_remember(&req).is_ok() {
            memories_submitted += 1;
        }
    }

    let mut graph_board_doc_id: Option<u64> = None;
    if !wiki.knowledge_graph.nodes.is_empty() {
        let board_title = format!("{} — Code Knowledge Graph", wiki.name);
        let created_board = client.post_raw(
            &format!("/api/wiki/spaces/{target_space_id}/nodes"),
            &json!({ "title": board_title, "kind": "board" }),
        )?;
        if let Some(board_doc_id) = created_board["id"].as_u64() {
            let wb = wiki.knowledge_graph.to_whiteboard(board_doc_id, 60);
            client.patch_board(
                board_doc_id,
                &json!({
                    "title": wb.title,
                    "nodes": wb.nodes,
                    "edges": wb.edges,
                }),
            )?;
            graph_board_doc_id = Some(board_doc_id);
        }
    }

    Ok(json!({
        "spaceId": target_space_id,
        "docsPublished": doc_ids.len(),
        "docIds": doc_ids,
        "graphBoardDocId": graph_board_doc_id,
        "memoriesSubmitted": memories_submitted,
    }))
}

#[allow(clippy::too_many_arguments)]
pub fn run_wiki_reverse(
    repo: &Path,
    out: Option<&Path>,
    name: Option<&str>,
    max_files: usize,
    state_file: Option<&Path>,
    auto_accept: bool,
    push: bool,
    space_id: Option<u64>,
    conn: &RemoteConnArgs,
) -> CliResult<CommandOutput> {
    let abs_repo = fs::canonicalize(repo).unwrap_or_else(|_| repo.to_path_buf());
    let wiki_dir = resolve_wiki_dir(out, Some(&abs_repo));
    let noema_path = resolve_noema_path(&wiki_dir, state_file);
    let mut noema = load_noema_state(&noema_path)?;

    let files = scan_local_codebase(&abs_repo, max_files)?;
    let derived_name = name
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .or_else(|| {
            abs_repo
                .file_name()
                .and_then(|n| n.to_str())
                .map(|s| format!("{s} Knowledge Wiki"))
        })
        .unwrap_or_else(|| "Codebase Knowledge Wiki".to_string());

    let mut outcome = reverse_engineer_codebase(
        &files,
        ReverseCodebaseOptions {
            name: derived_name,
            repo_root: Some(abs_repo.display().to_string()),
            now_label: "CLI".to_string(),
            auto_accept_memories: auto_accept,
        },
        &mut noema,
    );

    let push_info = if push {
        let info = push_wiki_to_server(&outcome.wiki, &noema, conn, space_id, name)?;
        outcome.wiki.append_log(
            "sync",
            format!(
                "Pushed {} docs and {} memories to OpenLark space {}",
                info["docsPublished"], info["memoriesSubmitted"], info["spaceId"]
            ),
            Vec::new(),
            "CLI",
        );
        Some(info)
    } else {
        None
    };

    write_wiki_dir(&wiki_dir, &outcome.wiki, &noema_path, &noema)?;

    Ok(CommandOutput::Json(json!({
        "wikiDir": wiki_dir,
        "noemaState": noema_path,
        "indexMd": wiki_dir.join("index.md"),
        "schemaMd": wiki_dir.join("SCHEMA.md"),
        "logMd": wiki_dir.join("log.md"),
        "knowledgeGraphJson": wiki_dir.join("graph/knowledge-graph.json"),
        "filesAnalyzed": outcome.files_analyzed,
        "modulesDetected": outcome.modules_detected,
        "symbolsExtracted": outcome.symbols_extracted,
        "routesDetected": outcome.routes_detected,
        "graphNodes": outcome.graph_nodes,
        "graphEdges": outcome.graph_edges,
        "compiledPages": outcome.wiki.pages.len(),
        "memoriesQueued": outcome.memories_queued,
        "memoriesAutoAccepted": outcome.memories_auto_accepted,
        "secretsRejected": outcome.secrets_rejected,
        "push": push_info,
    })))
}

pub fn run_wiki_ingest(
    path: &Path,
    wiki_dir: &Path,
    title: Option<&str>,
    state_file: Option<&Path>,
) -> CliResult<CommandOutput> {
    let mut wiki = load_wiki_dir(wiki_dir)?;
    let noema_path = resolve_noema_path(wiki_dir, state_file);
    let mut noema = load_noema_state(&noema_path)?;

    let content = fs::read_to_string(path)?;
    let rel_path = path.to_string_lossy().replace('\\', "/");
    let page = wiki.ingest_source(&rel_path, &content, title, &mut noema, "CLI");
    write_wiki_dir(wiki_dir, &wiki, &noema_path, &noema)?;

    Ok(CommandOutput::Json(json!({
        "wikiDir": wiki_dir,
        "slug": page.slug,
        "title": page.title,
        "links": page.links,
        "compiledPages": wiki.pages.len(),
    })))
}

pub fn run_wiki_query(
    question: &str,
    wiki_dir: &Path,
    file_back: bool,
    state_file: Option<&Path>,
) -> CliResult<CommandOutput> {
    let mut wiki = load_wiki_dir(wiki_dir)?;
    let noema_path = resolve_noema_path(wiki_dir, state_file);
    let noema = load_noema_state(&noema_path)?;

    let result = wiki.query(question, &noema, file_back, "CLI");
    write_wiki_dir(wiki_dir, &wiki, &noema_path, &noema)?;
    Ok(CommandOutput::Json(serde_json::to_value(result)?))
}

pub fn run_wiki_lint(
    wiki_dir: &Path,
    repo: Option<&Path>,
    state_file: Option<&Path>,
) -> CliResult<CommandOutput> {
    let mut wiki = load_wiki_dir(wiki_dir)?;
    let noema_path = resolve_noema_path(wiki_dir, state_file);
    let noema = load_noema_state(&noema_path)?;

    let fingerprints = if let Some(repo_path) = repo {
        let files = scan_local_codebase(repo_path, DEFAULT_MAX_FILES * 2)?;
        let map: HashMap<String, String> = files
            .into_iter()
            .map(|f| (f.rel_path, fingerprint_str(&f.content)))
            .collect();
        Some(map)
    } else {
        None
    };

    let report = wiki.lint(fingerprints.as_ref(), Some(&noema), "CLI");
    write_wiki_dir(wiki_dir, &wiki, &noema_path, &noema)?;
    Ok(CommandOutput::Json(serde_json::to_value(report)?))
}

pub fn run_wiki_push(
    wiki_dir: &Path,
    space_id: Option<u64>,
    name: Option<&str>,
    state_file: Option<&Path>,
    conn: &RemoteConnArgs,
) -> CliResult<CommandOutput> {
    let mut wiki = load_wiki_dir(wiki_dir)?;
    let noema_path = resolve_noema_path(wiki_dir, state_file);
    let noema = load_noema_state(&noema_path)?;

    let info = push_wiki_to_server(&wiki, &noema, conn, space_id, name)?;
    wiki.append_log(
        "sync",
        format!(
            "Pushed {} docs and {} memories to OpenLark space {}",
            info["docsPublished"], info["memoriesSubmitted"], info["spaceId"]
        ),
        Vec::new(),
        "CLI",
    );
    write_wiki_dir(wiki_dir, &wiki, &noema_path, &noema)?;
    Ok(CommandOutput::Json(info))
}

#[allow(clippy::too_many_arguments)]
pub fn run_wiki_graph(
    wiki_dir: &Path,
    repo: Option<&Path>,
    format: &str,
    focus: Option<&str>,
    depth: usize,
    path_from: Option<&str>,
    path_to: Option<&str>,
    max_nodes: usize,
    out: Option<&Path>,
) -> CliResult<CommandOutput> {
    let base_graph = if let Some(repo_path) = repo {
        let abs = fs::canonicalize(repo_path).unwrap_or_else(|_| repo_path.to_path_buf());
        let files = scan_local_codebase(&abs, DEFAULT_MAX_FILES)?;
        let mut scratch_noema = NoemaMemoryState::default();
        let name = abs
            .file_name()
            .and_then(|n| n.to_str())
            .map(str::to_string)
            .unwrap_or_else(|| "Codebase Knowledge Graph".to_string());
        reverse_engineer_codebase(
            &files,
            ReverseCodebaseOptions {
                name,
                repo_root: Some(abs.display().to_string()),
                now_label: "CLI".to_string(),
                auto_accept_memories: false,
            },
            &mut scratch_noema,
        )
        .wiki
        .knowledge_graph
    } else {
        load_wiki_dir(wiki_dir)?.knowledge_graph
    };

    if let (Some(src), Some(dst)) = (
        path_from.map(str::trim).filter(|s| !s.is_empty()),
        path_to.map(str::trim).filter(|s| !s.is_empty()),
    ) {
        let path_edges = base_graph.shortest_path(src, dst);
        let found = path_edges.is_some();
        let hops = path_edges.as_ref().map(|v| v.len()).unwrap_or(0);
        let val = json!({
            "from": src,
            "to": dst,
            "found": found,
            "hops": hops,
            "edges": path_edges.unwrap_or_default(),
        });
        if let Some(out_path) = out {
            let text = serde_json::to_string_pretty(&val)?;
            if let Some(p) = out_path.parent().filter(|p| !p.as_os_str().is_empty()) {
                fs::create_dir_all(p)?;
            }
            fs::write(out_path, &text)?;
        }
        return Ok(CommandOutput::Json(val));
    }

    let graph = match focus.map(str::trim).filter(|s| !s.is_empty()) {
        Some(f) => base_graph.ego_graph(f, depth),
        None => base_graph,
    };

    let fmt = format.trim().to_ascii_lowercase();
    let result = match fmt.as_str() {
        "summary" | "stats" => CommandOutput::Json(serde_json::to_value(graph.stats())?),
        "json" => CommandOutput::Json(serde_json::to_value(&graph)?),
        "board" | "whiteboard" => {
            CommandOutput::Json(serde_json::to_value(graph.to_whiteboard(0, max_nodes))?)
        }
        "mermaid" | "mmd" => CommandOutput::Raw(graph.to_mermaid(max_nodes)),
        "dot" | "graphviz" => CommandOutput::Raw(graph.to_dot(max_nodes)),
        "svg" => CommandOutput::Raw(graph.to_svg(max_nodes)),
        other => {
            return Err(CliError::Message(format!(
                "unknown graph format `{other}`; expected summary|json|mermaid|dot|svg|board"
            )));
        }
    };

    if let Some(out_path) = out {
        let content = match &result {
            CommandOutput::Json(v) => serde_json::to_string_pretty(v)?,
            CommandOutput::Raw(s) => s.clone(),
        };
        if let Some(p) = out_path.parent().filter(|p| !p.as_os_str().is_empty()) {
            fs::create_dir_all(p)?;
        }
        fs::write(out_path, &content)?;
        return Ok(CommandOutput::Json(json!({
            "format": fmt,
            "out": out_path,
            "bytes": content.len(),
            "nodes": graph.nodes.len(),
            "edges": graph.edges.len(),
        })));
    }

    Ok(result)
}

// ---------------------------------------------------------------------------
// Local MCP Tools for LLM-Wiki Codebase Knowledge Reverse-Engineering
// ---------------------------------------------------------------------------

pub fn list_wiki_mcp_tools() -> Vec<Value> {
    vec![
        json!({
            "name": "wiki_reverse_codebase",
            "description": "Reverse-engineer a local code repository into a Karpathy-style three-layer LLM-Wiki (SCHEMA.md, index.md, log.md, architecture, modules, concepts, APIs) + Noema memory.",
            "inputSchema": {
                "type": "object",
                "required": ["repoPath", "outDir"],
                "properties": {
                    "repoPath": { "type": "string" },
                    "outDir": { "type": "string" },
                    "name": { "type": "string" },
                    "maxFiles": { "type": "number" },
                    "autoAccept": { "type": "boolean" }
                }
            }
        }),
        json!({
            "name": "wiki_ingest_source",
            "description": "Ingest a local file into an existing LLM-Wiki directory, cross-linking matching modules and distilling Noema candidates.",
            "inputSchema": {
                "type": "object",
                "required": ["wikiDir", "path"],
                "properties": {
                    "wikiDir": { "type": "string" },
                    "path": { "type": "string" },
                    "title": { "type": "string" }
                }
            }
        }),
        json!({
            "name": "wiki_query",
            "description": "Query a compiled LLM-Wiki + Noema memory store and optionally file the answer back as a qa/ page.",
            "inputSchema": {
                "type": "object",
                "required": ["wikiDir", "query"],
                "properties": {
                    "wikiDir": { "type": "string" },
                    "query": { "type": "string" },
                    "fileBack": { "type": "boolean" }
                }
            }
        }),
        json!({
            "name": "wiki_lint",
            "description": "Lint an LLM-Wiki directory for broken [[wikilinks]], orphan pages, stale source hashes, and Noema conflicts.",
            "inputSchema": {
                "type": "object",
                "required": ["wikiDir"],
                "properties": {
                    "wikiDir": { "type": "string" },
                    "repoPath": { "type": "string" }
                }
            }
        }),
        json!({
            "name": "wiki_knowledge_graph",
            "description": "Query or export the reverse-engineered Code Knowledge Graph (summary, k-hop ego-graph focus, shortest semantic path, json, mermaid, dot, svg, whiteboard).",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "wikiDir": { "type": "string" },
                    "repoPath": { "type": "string" },
                    "format": { "type": "string", "enum": ["summary", "json", "mermaid", "dot", "svg", "board"] },
                    "focus": { "type": "string" },
                    "depth": { "type": "number" },
                    "pathFrom": { "type": "string" },
                    "pathTo": { "type": "string" },
                    "maxNodes": { "type": "number" }
                }
            }
        }),
    ]
}

pub fn try_dispatch_wiki_mcp_tool(name: &str, args: &Value) -> Option<Result<Value, String>> {
    match name {
        "wiki_reverse_codebase" => Some((|| {
            let repo_path = args
                .get("repoPath")
                .and_then(Value::as_str)
                .ok_or_else(|| "missing required argument `repoPath`".to_string())?;
            let out_dir = args
                .get("outDir")
                .and_then(Value::as_str)
                .ok_or_else(|| "missing required argument `outDir`".to_string())?;
            let wiki_name = args.get("name").and_then(Value::as_str);
            let max_files = args
                .get("maxFiles")
                .and_then(Value::as_u64)
                .unwrap_or(DEFAULT_MAX_FILES as u64) as usize;
            let auto_accept = args
                .get("autoAccept")
                .and_then(Value::as_bool)
                .unwrap_or(false);
            let conn = RemoteConnArgs::default();
            match run_wiki_reverse(
                Path::new(repo_path),
                Some(Path::new(out_dir)),
                wiki_name,
                max_files,
                None,
                auto_accept,
                false,
                None,
                &conn,
            )
            .map_err(|e| e.to_string())?
            {
                CommandOutput::Json(v) => Ok(v),
                CommandOutput::Raw(s) => Ok(json!({ "output": s })),
            }
        })()),
        "wiki_ingest_source" => Some((|| {
            let wiki_dir = args
                .get("wikiDir")
                .and_then(Value::as_str)
                .ok_or_else(|| "missing required argument `wikiDir`".to_string())?;
            let path = args
                .get("path")
                .and_then(Value::as_str)
                .ok_or_else(|| "missing required argument `path`".to_string())?;
            let title = args.get("title").and_then(Value::as_str);
            match run_wiki_ingest(Path::new(path), Path::new(wiki_dir), title, None)
                .map_err(|e| e.to_string())?
            {
                CommandOutput::Json(v) => Ok(v),
                CommandOutput::Raw(s) => Ok(json!({ "output": s })),
            }
        })()),
        "wiki_query" => Some((|| {
            let wiki_dir = args
                .get("wikiDir")
                .and_then(Value::as_str)
                .ok_or_else(|| "missing required argument `wikiDir`".to_string())?;
            let query = args
                .get("query")
                .and_then(Value::as_str)
                .ok_or_else(|| "missing required argument `query`".to_string())?;
            let file_back = args
                .get("fileBack")
                .and_then(Value::as_bool)
                .unwrap_or(false);
            match run_wiki_query(query, Path::new(wiki_dir), file_back, None)
                .map_err(|e| e.to_string())?
            {
                CommandOutput::Json(v) => Ok(v),
                CommandOutput::Raw(s) => Ok(json!({ "output": s })),
            }
        })()),
        "wiki_lint" => Some((|| {
            let wiki_dir = args
                .get("wikiDir")
                .and_then(Value::as_str)
                .ok_or_else(|| "missing required argument `wikiDir`".to_string())?;
            let repo_path = args.get("repoPath").and_then(Value::as_str).map(Path::new);
            match run_wiki_lint(Path::new(wiki_dir), repo_path, None)
                .map_err(|e| e.to_string())?
            {
                CommandOutput::Json(v) => Ok(v),
                CommandOutput::Raw(s) => Ok(json!({ "output": s })),
            }
        })()),
        "wiki_knowledge_graph" => Some((|| {
            let wiki_dir = args
                .get("wikiDir")
                .and_then(Value::as_str)
                .unwrap_or(DEFAULT_WIKI_DIR);
            let repo_path = args.get("repoPath").and_then(Value::as_str).map(Path::new);
            let format = args
                .get("format")
                .and_then(Value::as_str)
                .unwrap_or("summary");
            let focus = args.get("focus").and_then(Value::as_str);
            let depth = args.get("depth").and_then(Value::as_u64).unwrap_or(2) as usize;
            let path_from = args.get("pathFrom").and_then(Value::as_str);
            let path_to = args.get("pathTo").and_then(Value::as_str);
            let max_nodes = args
                .get("maxNodes")
                .and_then(Value::as_u64)
                .unwrap_or(80) as usize;
            match run_wiki_graph(
                Path::new(wiki_dir),
                repo_path,
                format,
                focus,
                depth,
                path_from,
                path_to,
                max_nodes,
                None,
            )
            .map_err(|e| e.to_string())?
            {
                CommandOutput::Json(v) => Ok(v),
                CommandOutput::Raw(s) => Ok(json!({ "format": format, "output": s })),
            }
        })()),
        _ => None,
    }
}
