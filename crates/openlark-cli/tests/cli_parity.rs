use std::io::Write;
use std::path::PathBuf;
use std::process::{Command, Output, Stdio};
use std::sync::atomic::{AtomicUsize, Ordering};

use openlark_server::{build_router, AppState};
use serde_json::{json, Value};

static PARITY_TEMP_COUNTER: AtomicUsize = AtomicUsize::new(0);

struct TempDir {
    path: PathBuf,
}

impl TempDir {
    fn new(prefix: &str) -> Self {
        let id = PARITY_TEMP_COUNTER.fetch_add(1, Ordering::Relaxed);
        let path = std::env::temp_dir().join(format!(
            "openlark_cli_parity_{prefix}_{}_{}",
            std::process::id(),
            id
        ));
        std::fs::create_dir_all(&path).expect("create temp dir");
        Self { path }
    }

    fn join(&self, name: &str) -> PathBuf {
        self.path.join(name)
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.path);
    }
}

fn bin_path() -> &'static str {
    env!("CARGO_BIN_EXE_openlark")
}

fn run_cli(args: &[&str]) -> Output {
    Command::new(bin_path())
        .args(args)
        .output()
        .expect("spawn openlark binary")
}

fn run_cli_raw(args: &[&str]) -> String {
    let out = run_cli(args);
    let stdout = String::from_utf8_lossy(&out.stdout).into_owned();
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        out.status.success(),
        "openlark {:?} failed: status={:?}\nstdout={stdout}\nstderr={stderr}",
        args,
        out.status.code()
    );
    stdout
}

fn run_cli_json(args: &[&str]) -> Value {
    let stdout = run_cli_raw(args);
    serde_json::from_str(&stdout).unwrap_or_else(|e| {
        panic!("expected JSON from openlark {:?}: {e}\nstdout={stdout}", args);
    })
}

#[test]
fn offline_noema_cli_full_lifecycle() {
    let dir = TempDir::new("offline_noema");
    let state_file = dir.join("noema.json");
    let state_arg = state_file.to_str().unwrap();

    // 1. Secret gate rejects credential material
    let secret = run_cli_json(&[
        "noema",
        "remember",
        "--state-file",
        state_arg,
        "OPENLARK_PAT=sk-secret-value-12345678",
    ]);
    assert_eq!(secret["route"], "rejected_secret");

    // 2. Submit valid decision candidate -> review-list -> accept
    let queued = run_cli_json(&[
        "noema",
        "remember",
        "--state-file",
        state_arg,
        "--kind",
        "decision",
        "--scope",
        "project",
        "--sensitivity",
        "internal",
        "--tags",
        "sync,rust",
        "OpenLark sync gateway must stay transform-free and sequence monotonic.",
    ]);
    assert_eq!(queued["route"], "queued");
    let cand_id = queued["candidate_id"].as_str().unwrap().to_string();

    let pending = run_cli_json(&["noema", "review-list", "--state-file", state_arg]);
    assert_eq!(pending.as_array().unwrap().len(), 1);
    assert_eq!(pending[0]["id"], cand_id);

    let decided = run_cli_json(&[
        "noema",
        "review",
        "--state-file",
        state_arg,
        &cand_id,
        "--decision",
        "accept",
    ]);
    assert_eq!(decided["outcome"], "accepted");
    let mem_id = decided["memory_id"].as_str().unwrap().to_string();

    // 3. Switch policy to auto_accept and distill a local markdown file
    let policy_state = run_cli_json(&[
        "noema",
        "policy",
        "--state-file",
        state_arg,
        "auto_accept",
    ]);
    assert_eq!(policy_state["writePolicy"], "auto_accept");

    let md_path = dir.join("arch.md");
    std::fs::write(
        &md_path,
        "# Noema Storage\n- Cortex uses markdown plus JSON frontmatter.\n- PageIndex builds hierarchical catalogs without vectors.\n",
    )
    .unwrap();
    let distilled = run_cli_json(&[
        "noema",
        "distill",
        "--state-file",
        state_arg,
        "--file",
        md_path.to_str().unwrap(),
        "--title",
        "Noema Architecture",
    ]);
    assert!(distilled["autoAccepted"].as_u64().unwrap() >= 1);

    // 4. PageIndex markdown + 3-source RRF recall + forget
    let index_md = run_cli_raw(&[
        "noema",
        "catalog",
        "--state-file",
        state_arg,
        "--markdown",
    ]);
    assert!(index_md.contains("# Noema Memory Catalog (index.md)"));

    let recall = run_cli_json(&[
        "noema",
        "recall",
        "--state-file",
        state_arg,
        "transform-free sync gateway",
        "--limit",
        "5",
    ]);
    assert!(!recall["hits"].as_array().unwrap().is_empty());

    let forgotten = run_cli_json(&[
        "noema",
        "forget",
        "--state-file",
        state_arg,
        &mem_id,
    ]);
    assert_eq!(forgotten["mode"], "tombstoned");
}

#[test]
fn cli_mcp_stdio_noema_tools_end_to_end() {
    let dir = TempDir::new("mcp_noema");
    let state_path = dir.join("mcp_noema.json");
    let md_path = dir.join("notes.md");
    std::fs::write(
        &md_path,
        "# Sync Notes\n- Reconnect sends lastSeq for incremental catchup.\n",
    )
    .unwrap();

    let mut child = Command::new(bin_path())
        .args(["mcp", "--transport", "stdio"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .expect("spawn openlark mcp");

    {
        let mut stdin = child.stdin.take().unwrap();
        let state_str = state_path.to_str().unwrap();
        let md_str = md_path.to_str().unwrap();
        let reqs = [
            json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/list" }),
            json!({
                "jsonrpc": "2.0",
                "id": 2,
                "method": "tools/call",
                "params": {
                    "name": "noema_remember",
                    "arguments": {
                        "text": "CRDT tombstone GC follows confirmed sequence watermark.",
                        "kind": "constraint",
                        "tags": ["crdt", "gc"],
                        "statePath": state_str
                    }
                }
            }),
            json!({
                "jsonrpc": "2.0",
                "id": 3,
                "method": "tools/call",
                "params": {
                    "name": "noema_review_list",
                    "arguments": { "statePath": state_str }
                }
            }),
            json!({
                "jsonrpc": "2.0",
                "id": 4,
                "method": "tools/call",
                "params": {
                    "name": "noema_distill_file",
                    "arguments": {
                        "path": md_str,
                        "title": "Sync Notes",
                        "statePath": state_str
                    }
                }
            }),
            json!({
                "jsonrpc": "2.0",
                "id": 5,
                "method": "tools/call",
                "params": {
                    "name": "noema_catalog",
                    "arguments": { "statePath": state_str, "markdown": true }
                }
            }),
        ];
        for r in reqs {
            writeln!(stdin, "{}", serde_json::to_string(&r).unwrap()).unwrap();
        }
    }

    let output = child.wait_with_output().unwrap();
    assert!(output.status.success());
    let stdout = String::from_utf8(output.stdout).unwrap();
    let lines: Vec<Value> = stdout
        .lines()
        .filter(|l| !l.trim().is_empty())
        .map(|l| serde_json::from_str(l).unwrap())
        .collect();
    assert_eq!(lines.len(), 5);

    let tool_names: Vec<&str> = lines[0]["result"]["tools"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|t| t["name"].as_str())
        .collect();
    for expected in [
        "noema_remember",
        "noema_recall",
        "noema_review_list",
        "noema_review_decide",
        "noema_catalog",
        "noema_distill_file",
    ] {
        assert!(tool_names.contains(&expected), "missing MCP tool {expected}");
    }

    let rem_text = lines[1]["result"]["content"][0]["text"].as_str().unwrap();
    let rem_val: Value = serde_json::from_str(rem_text).unwrap();
    assert_eq!(rem_val["route"], "queued");
    let cand_id = rem_val["candidate_id"].as_str().unwrap();

    let list_text = lines[2]["result"]["content"][0]["text"].as_str().unwrap();
    let list_val: Value = serde_json::from_str(list_text).unwrap();
    assert_eq!(list_val["candidates"][0]["id"], cand_id);

    let distill_text = lines[3]["result"]["content"][0]["text"].as_str().unwrap();
    let distill_val: Value = serde_json::from_str(distill_text).unwrap();
    assert!(distill_val["queued"].as_u64().unwrap() >= 1);

    // Accept the candidate and recall via a second short stdio call
    let mut child2 = Command::new(bin_path())
        .args(["mcp", "--transport", "stdio"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .expect("spawn openlark mcp round 2");
    {
        let mut stdin = child2.stdin.take().unwrap();
        let state_str = state_path.to_str().unwrap();
        let reqs = [
            json!({
                "jsonrpc": "2.0",
                "id": 10,
                "method": "tools/call",
                "params": {
                    "name": "noema_review_decide",
                    "arguments": {
                        "candidateId": cand_id,
                        "decision": "accept",
                        "statePath": state_str
                    }
                }
            }),
            json!({
                "jsonrpc": "2.0",
                "id": 11,
                "method": "tools/call",
                "params": {
                    "name": "noema_recall",
                    "arguments": {
                        "query": "tombstone GC watermark",
                        "statePath": state_str
                    }
                }
            }),
        ];
        for r in reqs {
            writeln!(stdin, "{}", serde_json::to_string(&r).unwrap()).unwrap();
        }
    }
    let out2 = child2.wait_with_output().unwrap();
    assert!(out2.status.success());
    let stdout2 = String::from_utf8(out2.stdout).unwrap();
    let lines2: Vec<Value> = stdout2
        .lines()
        .filter(|l| !l.trim().is_empty())
        .map(|l| serde_json::from_str(l).unwrap())
        .collect();
    let recall_text = lines2[1]["result"]["content"][0]["text"].as_str().unwrap();
    let recall_val: Value = serde_json::from_str(recall_text).unwrap();
    assert!(!recall_val["hits"].as_array().unwrap().is_empty());
}

#[test]
fn cli_full_client_parity_against_server() {
    let dir = TempDir::new("remote_parity");
    let session_file = dir.join("session.json");
    let session_arg = session_file.to_str().unwrap();

    let rt = tokio::runtime::Runtime::new().unwrap();
    let (addr, handle) = rt.block_on(async {
        let state = AppState::new_memory();
        let router = build_router(state);
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let handle = tokio::spawn(async move {
            let _ = axum::serve(listener, router).await;
        });
        (addr, handle)
    });
    let server_url = format!("http://{addr}");

    // 1. Auth register + saved session + me + PAT lifecycle
    let reg = run_cli_json(&[
        "auth",
        "register",
        "--server",
        &server_url,
        "--session-file",
        session_arg,
        "--email",
        "cli-tester@openlark.dev",
        "--password",
        "pass-12345",
        "--name",
        "CLI Tester",
        "--save",
    ]);
    assert!(reg["token"].as_str().is_some());
    assert!(session_file.exists());

    let me = run_cli_json(&["auth", "me", "--session-file", session_arg]);
    assert_eq!(me["user"]["email"], "cli-tester@openlark.dev");

    let pat = run_cli_json(&[
        "auth",
        "pat-create",
        "--session-file",
        session_arg,
        "--name",
        "cli-ci",
        "--scopes",
        "read,write",
    ]);
    let pat_id = pat["id"].as_u64().unwrap();
    let pat_list = run_cli_json(&["auth", "pat-list", "--session-file", session_arg]);
    assert!(!pat_list["tokens"].as_array().unwrap().is_empty());
    let revoked = run_cli_json(&[
        "auth",
        "pat-revoke",
        "--session-file",
        session_arg,
        &pat_id.to_string(),
    ]);
    assert_eq!(revoked["ok"], true);

    // 2. Workspace snapshot + search
    let snap = run_cli_json(&["workspace", "snapshot", "--session-file", session_arg]);
    let docs_arr = snap["docs"].as_array().unwrap();
    let sheet_doc_id = docs_arr
        .iter()
        .find(|d| d["kind"] == "sheet")
        .unwrap()["id"]
        .as_u64()
        .unwrap();
    let base_doc_id = docs_arr
        .iter()
        .find(|d| d["kind"] == "base")
        .unwrap()["id"]
        .as_u64()
        .unwrap();
    let slides_doc_id = docs_arr
        .iter()
        .find(|d| d["kind"] == "slides")
        .unwrap()["id"]
        .as_u64()
        .unwrap();
    let board_doc_id = docs_arr
        .iter()
        .find(|d| d["kind"] == "whiteboard" || d["kind"] == "board")
        .unwrap()["id"]
        .as_u64()
        .unwrap();

    let search = run_cli_json(&[
        "workspace",
        "search",
        "--session-file",
        session_arg,
        "同步",
    ]);
    assert!(search["docs"].is_array());

    // 3. Drive CRUD + save/read/comments/versions/upload/export/trash/restore
    let created = run_cli_json(&[
        "drive",
        "create",
        "--session-file",
        session_arg,
        "CLI Sync RFC",
        "--kind",
        "doc",
    ]);
    let doc_id = created["id"].as_u64().unwrap();

    let saved = run_cli_json(&[
        "drive",
        "save",
        "--session-file",
        session_arg,
        &doc_id.to_string(),
        "--markdown",
        "# CLI Sync RFC\n- Always enforce monotonic server sequence ordering.\n",
    ]);
    assert!(saved["markdown"].as_str().unwrap().contains("monotonic"));

    let read_back = run_cli_json(&[
        "drive",
        "read",
        "--session-file",
        session_arg,
        &doc_id.to_string(),
    ]);
    assert!(read_back["markdown"].as_str().unwrap().contains("CLI Sync RFC"));

    let starred = run_cli_json(&[
        "drive",
        "star",
        "--session-file",
        session_arg,
        &doc_id.to_string(),
    ]);
    assert_eq!(starred["starred"], true);

    let comment = run_cli_json(&[
        "drive",
        "comment-add",
        "--session-file",
        session_arg,
        &doc_id.to_string(),
        "LGTM from CLI",
    ]);
    assert_eq!(comment["body"], "LGTM from CLI");

    let comments = run_cli_json(&[
        "drive",
        "comments",
        "--session-file",
        session_arg,
        &doc_id.to_string(),
    ]);
    assert_eq!(comments.as_array().unwrap().len(), 1);

    let ver = run_cli_json(&[
        "drive",
        "version-create",
        "--session-file",
        session_arg,
        &doc_id.to_string(),
        "--title",
        "v1-cli",
    ]);
    assert_eq!(ver["title"], "v1-cli");

    let attach_file = dir.join("spec.txt");
    std::fs::write(&attach_file, b"hello openlark cli attachment").unwrap();
    let uploaded = run_cli_json(&[
        "drive",
        "upload",
        "--session-file",
        session_arg,
        &doc_id.to_string(),
        attach_file.to_str().unwrap(),
    ]);
    assert_eq!(uploaded["name"], "spec.txt");

    let export_path = dir.join("exported.md");
    let exported = run_cli_json(&[
        "drive",
        "export",
        "--session-file",
        session_arg,
        &doc_id.to_string(),
        "--format",
        "md",
        "-o",
        export_path.to_str().unwrap(),
    ]);
    assert!(exported["bytes"].as_u64().unwrap() > 0);
    assert!(export_path.exists());

    // 4. Wiki + Remote Noema + AI Ask
    let space = run_cli_json(&[
        "wiki",
        "create",
        "--session-file",
        session_arg,
        "CLI Engineering",
        "--description",
        "Created from openlark CLI",
    ]);
    assert_eq!(space["name"], "CLI Engineering");

    let rem = run_cli_json(&[
        "noema",
        "remember",
        "--session-file",
        session_arg,
        "--kind",
        "decision",
        "CLI remote parity routes directly through OpenLarkHttpClient.",
    ]);
    assert_eq!(rem["route"], "queued");
    let rem_cand = rem["candidate_id"].as_str().unwrap().to_string();

    let acc = run_cli_json(&[
        "noema",
        "review",
        "--session-file",
        session_arg,
        &rem_cand,
        "--decision",
        "accept",
    ]);
    assert_eq!(acc["outcome"], "accepted");

    let distilled = run_cli_json(&[
        "noema",
        "distill",
        "--session-file",
        session_arg,
        "--doc-id",
        &doc_id.to_string(),
    ]);
    assert_eq!(distilled["docId"], doc_id);

    let ai = run_cli_json(&[
        "ai",
        "ask",
        "--session-file",
        session_arg,
        "OpenLarkHttpClient remote parity",
    ]);
    assert!(ai["answer"].as_str().unwrap().contains("Noema"));
    assert_eq!(ai["engine"], "rust-local-rag+noema-rrf");

    // 5. Chat + Collab (Sheet/Base/Slides/Board) + Admin
    let sent = run_cli_json(&[
        "chat",
        "send",
        "--session-file",
        session_arg,
        "1",
        "CLI parity verified!",
    ]);
    assert_eq!(sent["content"], "CLI parity verified!");

    let sheet = run_cli_json(&[
        "collab",
        "sheet-patch",
        "--session-file",
        session_arg,
        &sheet_doc_id.to_string(),
        "--sheet-id",
        "1",
        "--cells-json",
        r#"[{"a1":"C1","raw":"42"}]"#,
    ]);
    assert!(sheet["sheets"].is_array());

    let base_added = run_cli_json(&[
        "collab",
        "base-add",
        "--session-file",
        session_arg,
        &base_doc_id.to_string(),
        "--title",
        "CLI Task",
        "--status",
        "in_progress",
        "--progress",
        "50",
    ]);
    let new_rec_id = base_added["records"]
        .as_array()
        .unwrap()
        .last()
        .unwrap()["id"]
        .as_u64()
        .unwrap();

    let base_patched = run_cli_json(&[
        "collab",
        "base-patch",
        "--session-file",
        session_arg,
        &base_doc_id.to_string(),
        &new_rec_id.to_string(),
        "--done",
        "true",
    ]);
    assert!(base_patched["records"].is_array());

    let slide_added = run_cli_json(&[
        "collab",
        "slide-add",
        "--session-file",
        session_arg,
        &slides_doc_id.to_string(),
        "--title",
        "CLI Slide",
        "--bullet",
        "Point A",
    ]);
    assert!(slide_added["pages"].is_array());

    let board_added = run_cli_json(&[
        "collab",
        "board-add-node",
        "--session-file",
        session_arg,
        &board_doc_id.to_string(),
        "--id",
        "cli-node-1",
        "--label",
        "CLI Node",
    ]);
    assert!(board_added["nodes"].is_array());

    let invited = run_cli_json(&[
        "admin",
        "member-invite",
        "--session-file",
        session_arg,
        "--email",
        "newbie@openlark.dev",
        "--name",
        "Newbie",
    ]);
    assert_eq!(invited["email"], "newbie@openlark.dev");

    let dlp = run_cli_json(&[
        "admin",
        "dlp-check",
        "--session-file",
        session_arg,
        "safe internal design summary",
    ]);
    assert!(dlp.get("hits").is_some() || dlp.get("blocked").is_some());

    let audit = run_cli_json(&[
        "admin",
        "audit",
        "--session-file",
        session_arg,
        "--limit",
        "5",
    ]);
    assert!(audit.is_array());

    // 6. Trash -> Restore -> Logout clears token
    let trashed = run_cli_json(&[
        "drive",
        "trash",
        "--session-file",
        session_arg,
        &doc_id.to_string(),
    ]);
    assert_eq!(trashed["trashed"], true);
    let restored = run_cli_json(&[
        "drive",
        "restore",
        "--session-file",
        session_arg,
        &doc_id.to_string(),
    ]);
    assert_eq!(restored["trashed"], false);

    let out = run_cli_json(&["auth", "logout", "--session-file", session_arg]);
    assert_eq!(out["ok"], true);
    let saved_after: Value =
        serde_json::from_str(&std::fs::read_to_string(&session_file).unwrap()).unwrap();
    assert!(saved_after["token"].is_null());

    handle.abort();
}

fn create_temp_sample_repo(root: &std::path::Path) {
    std::fs::create_dir_all(root.join("crates/core/src")).unwrap();
    std::fs::create_dir_all(root.join("crates/server/src")).unwrap();
    std::fs::write(
        root.join("README.md"),
        "# OrbitEngine\nLocal-first Rust + Graph workspace.\n- Enforces append-only log.md auditability.\n",
    )
    .unwrap();
    std::fs::write(
        root.join("crates/core/Cargo.toml"),
        "[package]\nname = \"orbit-core\"\n",
    )
    .unwrap();
    std::fs::write(
        root.join("crates/core/src/lib.rs"),
        "//! Core deterministic graph and sync state.\npub struct GraphNode { pub id: u64 }\npub fn build_graph() -> usize { 1 }\n",
    )
    .unwrap();
    std::fs::write(
        root.join("crates/server/Cargo.toml"),
        "[package]\nname = \"orbit-server\"\n[dependencies]\norbit-core = { path = \"../core\" }\n",
    )
    .unwrap();
    std::fs::write(
        root.join("crates/server/src/routes.rs"),
        "use orbit_core::build_graph;\npub fn routes() -> Router {\n    Router::new().route(\"/api/graph\", get(build_graph))\n}\n",
    )
    .unwrap();
}

#[test]
fn cli_wiki_reverse_codebase_ingest_query_lint_and_push_to_server() {
    let dir = TempDir::new("wiki_reverse");
    let repo_dir = dir.join("sample-repo");
    let wiki_dir = dir.join("compiled-wiki");
    create_temp_sample_repo(&repo_dir);

    let rev = run_cli_json(&[
        "wiki",
        "reverse",
        repo_dir.to_str().unwrap(),
        "--out",
        wiki_dir.to_str().unwrap(),
        "--name",
        "OrbitEngine Wiki",
        "--auto-accept",
    ]);
    assert_eq!(rev["modulesDetected"], 3); // root, core, server
    assert!(rev["compiledPages"].as_u64().unwrap() >= 5);
    assert!(rev["graphNodes"].as_u64().unwrap() >= 6);
    assert!(rev["graphEdges"].as_u64().unwrap() >= 4);
    assert!(rev["memoriesAutoAccepted"].as_u64().unwrap() >= 2);
    assert!(wiki_dir.join("SCHEMA.md").exists());
    assert!(wiki_dir.join("index.md").exists());
    assert!(wiki_dir.join("log.md").exists());
    assert!(wiki_dir.join("overview.md").exists());
    assert!(wiki_dir.join("architecture.md").exists());
    assert!(wiki_dir.join("modules/core.md").exists());
    assert!(wiki_dir.join("modules/server.md").exists());
    assert!(wiki_dir.join("apis/surfaces.md").exists());
    assert!(wiki_dir.join("graph/knowledge-graph.json").exists());
    assert!(wiki_dir.join("graph/knowledge-graph.mmd").exists());
    assert!(wiki_dir.join("graph/knowledge-graph.dot").exists());
    assert!(wiki_dir.join("graph/knowledge-graph.board.json").exists());
    assert!(wiki_dir.join("graph/knowledge-graph.svg").exists());

    // Verify `wiki graph` query & multi-format export modes
    let kg_summary = run_cli_json(&[
        "wiki",
        "graph",
        "--wiki-dir",
        wiki_dir.to_str().unwrap(),
        "--format",
        "summary",
    ]);
    assert!(kg_summary["totalNodes"].as_u64().unwrap() >= 6);
    assert!(!kg_summary["topHubs"].as_array().unwrap().is_empty());

    let kg_mmd = run_cli_raw(&[
        "wiki",
        "graph",
        "--wiki-dir",
        wiki_dir.to_str().unwrap(),
        "--focus",
        "server",
        "--depth",
        "2",
        "--format",
        "mermaid",
    ]);
    assert!(kg_mmd.contains("flowchart LR"));

    let kg_svg = run_cli_raw(&[
        "wiki",
        "graph",
        "--wiki-dir",
        wiki_dir.to_str().unwrap(),
        "--format",
        "svg",
    ]);
    assert!(kg_svg.contains("<svg"));

    let kg_path = run_cli_json(&[
        "wiki",
        "graph",
        "--wiki-dir",
        wiki_dir.to_str().unwrap(),
        "--path-from",
        "server",
        "--path-to",
        "core",
    ]);
    assert_eq!(kg_path["found"], true);
    assert!(kg_path["hops"].as_u64().unwrap() >= 1);

    // Ingest an extra design note
    let extra_note = dir.join("design-note.md");
    std::fs::write(
        &extra_note,
        "# Sync Invariant\nAll orbit-server mutations validate orbit-core graph sequence ids.\n",
    )
    .unwrap();
    let ing = run_cli_json(&[
        "wiki",
        "ingest",
        extra_note.to_str().unwrap(),
        "--wiki-dir",
        wiki_dir.to_str().unwrap(),
        "--title",
        "Sync Invariant",
    ]);
    assert!(ing["slug"].as_str().unwrap().starts_with("sources/"));

    // Query and file synthesis into qa/
    let q = run_cli_json(&[
        "wiki",
        "query",
        "orbit-server routes",
        "--wiki-dir",
        wiki_dir.to_str().unwrap(),
        "--file-back",
    ]);
    assert!(!q["matchedPages"].as_array().unwrap().is_empty());
    let qa_slug = q["filedPageSlug"].as_str().unwrap();
    assert!(wiki_dir.join(format!("{qa_slug}.md")).exists());

    // Lint against repo fingerprints (note: extra ingested note is outside repo_dir so check without --repo first)
    let lint_self = run_cli_json(&[
        "wiki",
        "lint",
        "--wiki-dir",
        wiki_dir.to_str().unwrap(),
    ]);
    assert_eq!(lint_self["healthy"], true);

    // Modify a repo source file and verify lint --repo catches stale source hash
    std::fs::write(
        repo_dir.join("crates/core/src/lib.rs"),
        "//! Modified\npub fn build_graph() -> usize { 2 }\n",
    )
    .unwrap();
    let lint_stale = run_cli_json(&[
        "wiki",
        "lint",
        "--wiki-dir",
        wiki_dir.to_str().unwrap(),
        "--repo",
        repo_dir.to_str().unwrap(),
    ]);
    assert_eq!(lint_stale["healthy"], false);
    assert!(lint_stale["staleSources"].as_u64().unwrap() >= 1);

    // Push compiled LLM-Wiki + Noema memories into a live OpenLark server Wiki Space
    let session_file = dir.join("push_session.json");
    let session_arg = session_file.to_str().unwrap();
    let rt = tokio::runtime::Runtime::new().unwrap();
    let (addr, handle) = rt.block_on(async {
        let state = AppState::new_memory();
        let router = build_router(state);
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let handle = tokio::spawn(async move {
            let _ = axum::serve(listener, router).await;
        });
        (addr, handle)
    });
    let server_url = format!("http://{addr}");

    let _reg = run_cli_json(&[
        "auth",
        "register",
        "--server",
        &server_url,
        "--session-file",
        session_arg,
        "--email",
        "wiki-push@openlark.dev",
        "--password",
        "pass-12345",
        "--save",
    ]);

    let pushed = run_cli_json(&[
        "wiki",
        "push",
        "--wiki-dir",
        wiki_dir.to_str().unwrap(),
        "--session-file",
        session_arg,
    ]);
    assert!(pushed["spaceId"].as_u64().unwrap() >= 1);
    assert!(pushed["docsPublished"].as_u64().unwrap() >= 6);
    assert!(pushed["graphBoardDocId"].as_u64().unwrap() >= 1);
    assert!(pushed["memoriesSubmitted"].as_u64().unwrap() >= 2);

    let spaces = run_cli_json(&["wiki", "list", "--session-file", session_arg]);
    assert!(spaces["spaces"]
        .as_array()
        .unwrap()
        .iter()
        .any(|s| s["name"] == "OrbitEngine Wiki"));

    handle.abort();
}

#[test]
fn cli_mcp_stdio_llm_wiki_tools_end_to_end() {
    let dir = TempDir::new("mcp_wiki");
    let repo_dir = dir.join("repo");
    let wiki_dir = dir.join("wiki");
    create_temp_sample_repo(&repo_dir);

    let extra = dir.join("adr.md");
    std::fs::write(&extra, "# ADR\norbit-core enforces acyclic edges.\n").unwrap();

    let mut child = Command::new(bin_path())
        .args(["mcp", "--transport", "stdio"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .expect("spawn openlark mcp");

    {
        let mut stdin = child.stdin.take().unwrap();
        let reqs = [
            json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/list" }),
            json!({
                "jsonrpc": "2.0",
                "id": 2,
                "method": "tools/call",
                "params": {
                    "name": "wiki_reverse_codebase",
                    "arguments": {
                        "repoPath": repo_dir.to_str().unwrap(),
                        "outDir": wiki_dir.to_str().unwrap(),
                        "autoAccept": true
                    }
                }
            }),
            json!({
                "jsonrpc": "2.0",
                "id": 3,
                "method": "tools/call",
                "params": {
                    "name": "wiki_ingest_source",
                    "arguments": {
                        "wikiDir": wiki_dir.to_str().unwrap(),
                        "path": extra.to_str().unwrap(),
                        "title": "ADR Acyclic Edges"
                    }
                }
            }),
            json!({
                "jsonrpc": "2.0",
                "id": 4,
                "method": "tools/call",
                "params": {
                    "name": "wiki_query",
                    "arguments": {
                        "wikiDir": wiki_dir.to_str().unwrap(),
                        "query": "orbit-core acyclic",
                        "fileBack": true
                    }
                }
            }),
            json!({
                "jsonrpc": "2.0",
                "id": 5,
                "method": "tools/call",
                "params": {
                    "name": "wiki_lint",
                    "arguments": {
                        "wikiDir": wiki_dir.to_str().unwrap()
                    }
                }
            }),
            json!({
                "jsonrpc": "2.0",
                "id": 6,
                "method": "tools/call",
                "params": {
                    "name": "wiki_knowledge_graph",
                    "arguments": {
                        "wikiDir": wiki_dir.to_str().unwrap(),
                        "focus": "server",
                        "format": "mermaid"
                    }
                }
            }),
        ];
        for r in reqs {
            writeln!(stdin, "{}", serde_json::to_string(&r).unwrap()).unwrap();
        }
    }

    let output = child.wait_with_output().unwrap();
    assert!(output.status.success());
    let stdout = String::from_utf8(output.stdout).unwrap();
    let lines: Vec<Value> = stdout
        .lines()
        .filter(|l| !l.trim().is_empty())
        .map(|l| serde_json::from_str(l).unwrap())
        .collect();
    assert_eq!(lines.len(), 6);

    let tool_names: Vec<&str> = lines[0]["result"]["tools"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|t| t["name"].as_str())
        .collect();
    for expected in [
        "wiki_reverse_codebase",
        "wiki_ingest_source",
        "wiki_query",
        "wiki_lint",
        "wiki_knowledge_graph",
    ] {
        assert!(tool_names.contains(&expected), "missing MCP tool {expected}");
    }

    let rev_val: Value =
        serde_json::from_str(lines[1]["result"]["content"][0]["text"].as_str().unwrap()).unwrap();
    assert_eq!(rev_val["modulesDetected"], 3);

    let query_val: Value =
        serde_json::from_str(lines[3]["result"]["content"][0]["text"].as_str().unwrap()).unwrap();
    assert!(query_val["filedPageSlug"].as_str().is_some());

    let lint_val: Value =
        serde_json::from_str(lines[4]["result"]["content"][0]["text"].as_str().unwrap()).unwrap();
    assert_eq!(lint_val["healthy"], true);

    let kg_val: Value =
        serde_json::from_str(lines[5]["result"]["content"][0]["text"].as_str().unwrap()).unwrap();
    assert_eq!(kg_val["format"], "mermaid");
    assert!(kg_val["output"].as_str().unwrap().contains("flowchart LR"));
}

