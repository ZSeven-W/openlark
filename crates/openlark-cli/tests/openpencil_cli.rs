use std::io::Write;
use std::path::PathBuf;
use std::process::{Command, Output, Stdio};
use std::sync::atomic::{AtomicUsize, Ordering};

use openlark_core::openpencil::{extract_openpencil_blocks_from_markdown, OpDocument};
use openlark_server::{build_router, AppState};
use serde_json::{json, Value};

static TEMP_COUNTER: AtomicUsize = AtomicUsize::new(0);

struct TempDir {
    path: PathBuf,
}

impl TempDir {
    fn new(prefix: &str) -> Self {
        let id = TEMP_COUNTER.fetch_add(1, Ordering::Relaxed);
        let path = std::env::temp_dir().join(format!(
            "openlark_op_cli_{prefix}_{}_{}",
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

fn repo_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .parent()
        .unwrap()
        .to_path_buf()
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

fn run_cli_json(args: &[&str]) -> Value {
    let out = run_cli(args);
    let stdout = String::from_utf8_lossy(&out.stdout);
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        out.status.success(),
        "openlark {:?} failed: status={:?}\nstdout={stdout}\nstderr={stderr}",
        args,
        out.status.code()
    );
    serde_json::from_str(&stdout)
        .unwrap_or_else(|e| panic!("invalid JSON stdout from {:?}: {e}\n{stdout}", args))
}

#[test]
fn design_offline_subcommands_with_templates_and_real_repo_op_files() {
    let dir = TempDir::new("offline");
    let created_op = dir.join("starter.op");
    let svg_out = dir.join("find-replace.svg");
    let code_out = dir.join("jiange.tsx");
    let gen_out = dir.join("generated.op");

    // 1. design new --template <kind> -o file.op
    let new_res = run_cli_json(&[
        "design",
        "new",
        "--template",
        "landing-hero",
        "--title",
        "Launch Hero",
        "-o",
        created_op.to_str().unwrap(),
    ]);
    assert_eq!(new_res["ok"], true);
    assert_eq!(new_res["template"], "landing-hero");
    assert!(created_op.exists());
    let parsed_new = OpDocument::from_op_json(&std::fs::read_to_string(&created_op).unwrap()).unwrap();
    assert_eq!(parsed_new.name, "Launch Hero");

    // 2. design lint on real design/find-replace.op and design/jiange.op
    let find_replace = repo_root().join("design/find-replace.op");
    let jiange = repo_root().join("design/jiange.op");

    let lint_fr = run_cli_json(&["design", "lint", find_replace.to_str().unwrap()]);
    assert_eq!(lint_fr["page"], 0);
    assert!(lint_fr["issues"].is_array());

    let lint_jg = run_cli_json(&["design", "lint", jiange.to_str().unwrap()]);
    assert_eq!(lint_jg["page"], 0);
    assert!(lint_jg["issues"].is_array());

    // 3. design svg (file output + raw stdout)
    let svg_res = run_cli_json(&[
        "design",
        "svg",
        find_replace.to_str().unwrap(),
        "--page",
        "0",
        "-o",
        svg_out.to_str().unwrap(),
    ]);
    assert_eq!(svg_res["ok"], true);
    let svg_text = std::fs::read_to_string(&svg_out).unwrap();
    assert!(svg_text.contains("<svg") && svg_text.contains("</svg>"));

    let svg_stdout = run_cli(&["design", "svg", created_op.to_str().unwrap()]);
    assert!(svg_stdout.status.success());
    let svg_raw = String::from_utf8_lossy(&svg_stdout.stdout);
    assert!(svg_raw.contains("<svg") && svg_raw.contains("Launch Hero") || svg_raw.contains("OpenLark Studio"));

    // 4. design code across all 4 targets
    for (target, expected_snippet) in [
        ("html", "<div"),
        ("react", "export function"),
        ("css", ":root {"),
        ("arkts", "@Component"),
    ] {
        let out = run_cli(&[
            "design",
            "code",
            find_replace.to_str().unwrap(),
            "--target",
            target,
        ]);
        assert!(out.status.success(), "design code --target {target} failed");
        let code = String::from_utf8_lossy(&out.stdout);
        assert!(
            code.contains(expected_snippet),
            "target {target} missing '{expected_snippet}'"
        );
    }

    let code_file_res = run_cli_json(&[
        "design",
        "code",
        jiange.to_str().unwrap(),
        "--target",
        "react",
        "-o",
        code_out.to_str().unwrap(),
    ]);
    assert_eq!(code_file_res["ok"], true);
    assert!(std::fs::read_to_string(&code_out)
        .unwrap()
        .contains("export function"));

    // 5. design generate (offline Built-in Harness)
    let gen_res = run_cli_json(&[
        "design",
        "generate",
        "Add a dark green analytics footer card",
        "--file",
        created_op.to_str().unwrap(),
        "-o",
        gen_out.to_str().unwrap(),
    ]);
    assert_eq!(gen_res["ok"], true);
    assert_eq!(gen_res["engine"], "builtin-offline");
    let gen_doc = OpDocument::from_op_json(&std::fs::read_to_string(&gen_out).unwrap()).unwrap();
    assert!(gen_doc.total_node_count() > parsed_new.total_node_count());

    // 6. Verify external `design bridge` subcommand is NOT exposed
    let bridge_attempt = run_cli(&["design", "bridge", created_op.to_str().unwrap()]);
    assert!(!bridge_attempt.status.success());
}

#[test]
fn design_push_pull_and_server_generate_end_to_end() {
    let dir = TempDir::new("remote_push_pull");
    let pulled_path = dir.join("pulled_jiange.op");
    let jiange = repo_root().join("design/jiange.op");

    let rt = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .unwrap();
    let base_url = rt.block_on(async {
        let state = AppState::new_memory();
        let app = build_router(state);
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move {
            let _ = axum::serve(listener, app).await;
        });
        format!("http://{addr}")
    });

    // 1. Push real design/jiange.op to OpenLark server
    let pushed = run_cli_json(&[
        "design",
        "push",
        jiange.to_str().unwrap(),
        "--server",
        &base_url,
        "--title",
        "Jiange Full Design",
    ]);
    let design_id = pushed["id"].as_u64().unwrap();
    assert_eq!(pushed["title"], "Jiange Full Design");
    assert_eq!(pushed["version"], 1);

    // 2. Pull it back to disk and verify lossless 498 nodes
    let pulled = run_cli_json(&[
        "design",
        "pull",
        &design_id.to_string(),
        "--server",
        &base_url,
        "-o",
        pulled_path.to_str().unwrap(),
    ]);
    assert_eq!(pulled["ok"], true);
    let reparsed =
        OpDocument::from_op_json(&std::fs::read_to_string(&pulled_path).unwrap()).unwrap();
    assert_eq!(reparsed.total_node_count(), 498);

    // 3. Server-backed `design generate` via Built-in Harness
    let generated = run_cli_json(&[
        "design",
        "generate",
        "Add release status banner",
        "--server",
        &base_url,
        "--design-id",
        &design_id.to_string(),
    ]);
    assert_eq!(generated["engine"], "builtin-offline");
    assert_eq!(generated["design"]["version"], 2);
}

#[test]
fn cli_mcp_stdio_design_tools_end_to_end() {
    let dir = TempDir::new("mcp_design");
    let op_file = dir.join("mcp_card.op");
    let md_file = dir.join("spec.md");
    std::fs::write(&md_file, "# Product Spec\n\nOverview paragraph.\n").unwrap();

    let mut child = Command::new(bin_path())
        .args(["mcp", "--transport", "stdio"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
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
                    "name": "design_create",
                    "arguments": {
                        "template": "ui-card",
                        "title": "CLI MCP Card",
                        "file": op_file.to_str().unwrap()
                    }
                }
            }),
            json!({
                "jsonrpc": "2.0",
                "id": 3,
                "method": "tools/call",
                "params": {
                    "name": "design_list",
                    "arguments": { "dir": dir.path.to_str().unwrap() }
                }
            }),
            json!({
                "jsonrpc": "2.0",
                "id": 4,
                "method": "tools/call",
                "params": {
                    "name": "design_update_node",
                    "arguments": {
                        "file": op_file.to_str().unwrap(),
                        "nodeId": "card-kpi",
                        "text": "42,000"
                    }
                }
            }),
            json!({
                "jsonrpc": "2.0",
                "id": 5,
                "method": "tools/call",
                "params": {
                    "name": "design_export_svg",
                    "arguments": { "file": op_file.to_str().unwrap() }
                }
            }),
            json!({
                "jsonrpc": "2.0",
                "id": 6,
                "method": "tools/call",
                "params": {
                    "name": "design_export_code",
                    "arguments": { "file": op_file.to_str().unwrap(), "target": "arkts" }
                }
            }),
            json!({
                "jsonrpc": "2.0",
                "id": 7,
                "method": "tools/call",
                "params": {
                    "name": "design_lint",
                    "arguments": { "file": op_file.to_str().unwrap() }
                }
            }),
            json!({
                "jsonrpc": "2.0",
                "id": 8,
                "method": "tools/call",
                "params": {
                    "name": "design_ai_generate",
                    "arguments": {
                        "file": op_file.to_str().unwrap(),
                        "prompt": "Add onboarding CTA section"
                    }
                }
            }),
            json!({
                "jsonrpc": "2.0",
                "id": 9,
                "method": "tools/call",
                "params": {
                    "name": "doc_insert_openpencil",
                    "arguments": {
                        "file": md_file.to_str().unwrap(),
                        "designFile": op_file.to_str().unwrap()
                    }
                }
            }),
        ];
        for req in reqs {
            writeln!(stdin, "{}", serde_json::to_string(&req).unwrap()).unwrap();
        }
    }

    let output = child.wait_with_output().expect("wait openlark mcp");
    assert!(output.status.success());
    let stdout = String::from_utf8_lossy(&output.stdout);
    let responses: Vec<Value> = stdout
        .lines()
        .filter(|l| !l.trim().is_empty())
        .map(|l| serde_json::from_str(l).unwrap())
        .collect();
    assert_eq!(responses.len(), 9);

    let tool_names: Vec<&str> = responses[0]["result"]["tools"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|t| t["name"].as_str())
        .collect();
    assert!(tool_names.contains(&"design_create"));
    assert!(tool_names.contains(&"design_ai_generate"));
    assert!(tool_names.contains(&"doc_insert_openpencil"));
    assert!(!tool_names.contains(&"openpencil_bridge_push"));

    // Verify SVG contains updated text 42,000
    let svg_payload: Value =
        serde_json::from_str(responses[4]["result"]["content"][0]["text"].as_str().unwrap())
            .unwrap();
    assert!(svg_payload["svg"].as_str().unwrap().contains("42,000"));

    // Verify ArkTS export succeeded
    let code_payload: Value =
        serde_json::from_str(responses[5]["result"]["content"][0]["text"].as_str().unwrap())
            .unwrap();
    assert!(code_payload["code"].as_str().unwrap().contains("@Component"));

    // Verify Markdown file now has a valid ```openpencil block
    let final_md = std::fs::read_to_string(&md_file).unwrap();
    assert!(final_md.contains("```openpencil\n"));
    let blocks = extract_openpencil_blocks_from_markdown(&final_md);
    assert_eq!(blocks.len(), 1);
    assert_eq!(blocks[0].name, "CLI MCP Card");
}

#[test]
fn typed_http_client_design_and_harness_methods_end_to_end() {
    use openlark_core::client::OpenLarkHttpClient;
    use openlark_core::openpencil::{DesignAiGenerateRequest, HarnessConfigUpdate};

    let rt = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .unwrap();
    let base_url = rt.block_on(async {
        let state = AppState::new_memory();
        let app = build_router(state);
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move {
            let _ = axum::serve(listener, app).await;
        });
        format!("http://{addr}")
    });

    let client = OpenLarkHttpClient::new(base_url).unwrap();
    let templates = client.list_design_templates().unwrap();
    assert_eq!(templates.len(), 5);

    let created = client
        .create_design_from_template("component-kit", Some("SDK Component Kit"))
        .unwrap();
    assert_eq!(created.title, "SDK Component Kit");

    let list = client.list_designs().unwrap();
    assert_eq!(list.len(), 1);

    let svg = client.get_design_svg(created.id, 0).unwrap();
    assert!(svg.contains("<svg"));

    let code = client.get_design_code(created.id, "css", 0).unwrap();
    assert!(code.code.contains(":root {"));

    let lint = client.get_design_lint(created.id, 0).unwrap();
    assert_eq!(lint.design_id, created.id);

    let cfg = client
        .put_harness_config(&HarnessConfigUpdate {
            base_url: "https://api.openai.com/v1".into(),
            model: "gpt-4o-mini".into(),
            api_key: Some("sk-client-test-1234567890".into()),
            temperature: Some(0.3),
            system_prompt: Some("OpenPencil system prompt".into()),
        })
        .unwrap();
    assert!(cfg.has_api_key);
    assert_eq!(cfg.api_key_masked.as_deref(), Some("sk-c...7890"));

    let gen_resp = client
        .ai_generate_design(
            created.id,
            &DesignAiGenerateRequest {
                prompt: "Add a purple status banner".into(),
                page: Some(0),
                mode: Some("refine".into()),
            },
        )
        .unwrap();
    assert_eq!(gen_resp.design.version, 2);

    let versions = client.list_design_versions(created.id).unwrap();
    assert_eq!(versions.len(), 2);

    let restored = client.restore_design_version(created.id, 1).unwrap();
    assert_eq!(restored.version, 3);

    let exported = client.export_design_op(created.id).unwrap();
    assert!(OpDocument::from_op_json(&exported).is_ok());
}
