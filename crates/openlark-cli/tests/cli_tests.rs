use std::io::Write;
use std::path::PathBuf;
use std::process::{Command, Output, Stdio};
use std::sync::atomic::{AtomicUsize, Ordering};

use openlark_cli::mcp::{McpServer, PROTOCOL_VERSION, SERVER_NAME};
use openlark_cli::VERSION;
use openlark_core::base_engine::{BaseField, BaseSnapshot, BaseTableSchema, FieldType};
use openlark_core::model::{BoardEdge, BoardNode, SlideDeck, SlidePage, WhiteboardDoc};
use openlark_core::sdk::{BoardSdk, PresentationSdk};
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
            "openlark_cli_test_{prefix}_{}_{}",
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
fn version_command_prints_pure_rust_version() {
    let out = run_cli(&["version"]);
    assert!(out.status.success());
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(
        stdout.contains(&format!("openlark {}", env!("CARGO_PKG_VERSION"))),
        "expected the crate version, got: {stdout}"
    );
}

#[test]
fn error_exits_nonzero_with_openlark_prefix_on_stderr() {
    let out = run_cli(&["sheet", "inspect", "/nonexistent/path/missing.xlsx"]);
    assert!(!out.status.success());
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        stderr.starts_with("openlark: "),
        "expected stderr to start with 'openlark: ', got: {stderr}"
    );
}

#[test]
fn mcp_stdio_roundtrip_via_binary() {
    let dir = TempDir::new("mcp_stdio");
    let csv_path = dir.join("sales.csv");
    std::fs::write(&csv_path, "Item,Qty,Price,Total\nWidget,3,25,=B2*C2\n").unwrap();

    let md_path = dir.join("spec.md");
    std::fs::write(&md_path, "# Intro\n\nAlpha beta gamma\n").unwrap();

    let mmd_path = dir.join("flow.mmd");
    std::fs::write(&mmd_path, "flowchart LR\n  A[Start] --> B[Finish]\n").unwrap();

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
            json!({ "jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {} }),
            json!({ "jsonrpc": "2.0", "method": "notifications/initialized" }),
            json!({ "jsonrpc": "2.0", "id": 2, "method": "ping" }),
            json!({ "jsonrpc": "2.0", "id": 3, "method": "tools/list" }),
            json!({
                "jsonrpc": "2.0",
                "id": 4,
                "method": "tools/call",
                "params": { "name": "sheet_inspect", "arguments": { "path": csv_path.to_str().unwrap() } }
            }),
            json!({
                "jsonrpc": "2.0",
                "id": 5,
                "method": "tools/call",
                "params": {
                    "name": "doc_patch",
                    "arguments": {
                        "path": md_path.to_str().unwrap(),
                        "ops": [{ "op": "replaceText", "find": "Alpha", "replace": "Omega" }]
                    }
                }
            }),
            json!({
                "jsonrpc": "2.0",
                "id": 6,
                "method": "tools/call",
                "params": { "name": "board_render_svg", "arguments": { "path": mmd_path.to_str().unwrap() } }
            }),
        ];
        for r in reqs {
            writeln!(stdin, "{}", r).unwrap();
        }
        writeln!(stdin, "{{invalid json").unwrap();
    }

    let output = child.wait_with_output().unwrap();
    assert!(
        output.status.success(),
        "mcp stdio failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let stdout = String::from_utf8(output.stdout).unwrap();
    let lines: Vec<Value> = stdout
        .lines()
        .filter(|l| !l.trim().is_empty())
        .map(|l| serde_json::from_str(l).unwrap())
        .collect();

    // 6 requests + 1 parse error = 7 responses (notification produced 0 responses)
    assert_eq!(lines.len(), 7, "unexpected response count: {stdout}");

    assert_eq!(lines[0]["id"], 1);
    assert_eq!(lines[0]["result"]["protocolVersion"], PROTOCOL_VERSION);
    assert_eq!(lines[0]["result"]["serverInfo"]["name"], SERVER_NAME);
    assert_eq!(lines[0]["result"]["serverInfo"]["version"], VERSION);

    assert_eq!(lines[1]["id"], 2);
    assert_eq!(lines[1]["result"], json!({}));

    assert_eq!(lines[2]["id"], 3);
    let tools = lines[2]["result"]["tools"].as_array().unwrap();
    assert_eq!(tools.len(), 39);

    assert_eq!(lines[3]["id"], 4);
    let sheet_text = lines[3]["result"]["content"][0]["text"].as_str().unwrap();
    let sheet_val: Value = serde_json::from_str(sheet_text).unwrap();
    assert_eq!(sheet_val["totalFormulas"], 1);
    assert_eq!(sheet_val["totalCells"], 8);

    assert_eq!(lines[4]["id"], 5);
    let doc_text = lines[4]["result"]["content"][0]["text"].as_str().unwrap();
    let doc_val: Value = serde_json::from_str(doc_text).unwrap();
    assert_eq!(doc_val["applied"], 1);
    let updated_md = std::fs::read_to_string(&md_path).unwrap();
    assert!(updated_md.contains("Omega beta gamma"));

    assert_eq!(lines[5]["id"], 6);
    let board_text = lines[5]["result"]["content"][0]["text"].as_str().unwrap();
    let board_val: Value = serde_json::from_str(board_text).unwrap();
    assert!(board_val["svg"].as_str().unwrap().contains("<svg"));

    assert_eq!(lines[6]["error"]["code"], -32700);
}

#[tokio::test]
async fn mcp_http_endpoints_work() {
    let dir = TempDir::new("mcp_http");
    let csv_path = dir.join("data.csv");
    std::fs::write(&csv_path, "A,B\n10,=A2*2\n").unwrap();

    let srv = McpServer::new(VERSION);
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let router = srv.router();
    let handle = tokio::spawn(async move {
        let _ = axum::serve(listener, router).await;
    });

    let base = format!("http://{addr}");
    let client = reqwest::Client::new();

    // GET /healthz
    let health_resp = client.get(format!("{base}/healthz")).send().await.unwrap();
    assert_eq!(health_resp.status(), 200);
    let health_json: Value = health_resp.json().await.unwrap();
    assert_eq!(health_json["ok"], true);
    assert_eq!(health_json["service"], "openlark-mcp");

    // OPTIONS /mcp
    let opt_resp = client
        .request(reqwest::Method::OPTIONS, format!("{base}/mcp"))
        .send()
        .await
        .unwrap();
    assert_eq!(opt_resp.status(), 204);
    assert_eq!(
        opt_resp
            .headers()
            .get("access-control-expose-headers")
            .and_then(|v| v.to_str().ok()),
        Some("Mcp-Session-Id")
    );

    // POST /mcp initialize -> assigns Mcp-Session-Id
    let init_resp = client
        .post(format!("{base}/mcp"))
        .json(&json!({ "jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {} }))
        .send()
        .await
        .unwrap();
    assert_eq!(init_resp.status(), 200);
    let sid = init_resp
        .headers()
        .get("mcp-session-id")
        .and_then(|v| v.to_str().ok())
        .unwrap()
        .to_string();
    assert!(!sid.is_empty());
    assert!(srv.has_session(&sid));
    let init_json: Value = init_resp.json().await.unwrap();
    assert_eq!(init_json["result"]["protocolVersion"], PROTOCOL_VERSION);

    // POST /mcp notification -> 202 Accepted
    let notif_resp = client
        .post(format!("{base}/mcp"))
        .header("Mcp-Session-Id", &sid)
        .json(&json!({ "jsonrpc": "2.0", "method": "notifications/initialized" }))
        .send()
        .await
        .unwrap();
    assert_eq!(notif_resp.status(), 202);

    // POST /mcp tools/call
    let call_resp = client
        .post(format!("{base}/mcp"))
        .header("Mcp-Session-Id", &sid)
        .json(&json!({
            "jsonrpc": "2.0",
            "id": 2,
            "method": "tools/call",
            "params": {
                "name": "sheet_verify",
                "arguments": { "path": csv_path.to_str().unwrap() }
            }
        }))
        .send()
        .await
        .unwrap();
    assert_eq!(call_resp.status(), 200);
    let call_json: Value = call_resp.json().await.unwrap();
    let verify_text = call_json["result"]["content"][0]["text"].as_str().unwrap();
    let verify_val: Value = serde_json::from_str(verify_text).unwrap();
    assert_eq!(verify_val["ok"], true);

    // GET /mcp?once=1 SSE ready event
    let sse_resp = client
        .get(format!("{base}/mcp?once=1"))
        .header("Mcp-Session-Id", &sid)
        .send()
        .await
        .unwrap();
    assert_eq!(sse_resp.status(), 200);
    assert!(sse_resp
        .headers()
        .get("content-type")
        .and_then(|v| v.to_str().ok())
        .unwrap_or("")
        .contains("text/event-stream"));
    let sse_body = sse_resp.text().await.unwrap();
    assert!(sse_body.contains("event: ready"));
    assert!(sse_body.contains("2024-11-05"));

    // DELETE /mcp -> 204 No Content & clears session
    let del_resp = client
        .delete(format!("{base}/mcp"))
        .header("Mcp-Session-Id", &sid)
        .send()
        .await
        .unwrap();
    assert_eq!(del_resp.status(), 204);
    assert!(!srv.has_session(&sid));

    handle.abort();
}

#[test]
fn sheet_cli_supports_csv_tsv_xlsx_and_convert() {
    let dir = TempDir::new("sheet");
    let csv_path = dir.join("budget.csv");
    std::fs::write(&csv_path, "Item,Amount,Double\nRent,1000,=B2*2\nTax,200,=B3/0\n").unwrap();

    let inspect = run_cli_json(&["sheet", "inspect", csv_path.to_str().unwrap(), "--detail", "full"]);
    assert_eq!(inspect["totalFormulas"], 2);
    assert_eq!(inspect["totalErrors"], 1);

    let query = run_cli_json(&["sheet", "query", csv_path.to_str().unwrap(), "--errors"]);
    assert_eq!(query["total"], 1);
    assert_eq!(query["cells"][0]["a1"], "C3");

    let verify = run_cli_json(&["sheet", "verify", csv_path.to_str().unwrap()]);
    assert_eq!(verify["ok"], false);
    assert_eq!(verify["errorCount"], 1);

    // Dry run patch should not modify file
    let dry = run_cli_json(&[
        "sheet",
        "patch",
        csv_path.to_str().unwrap(),
        "--ops",
        r#"[{"op":"setCell","a1":"B3","raw":"50"}]"#,
        "--dry-run",
    ]);
    assert_eq!(dry["dryRun"], true);
    assert!(std::fs::read_to_string(&csv_path).unwrap().contains("200"));

    // Real patch fixing error -> verify ok
    let xlsx_path = dir.join("budget.xlsx");
    let _ = run_cli_json(&[
        "sheet",
        "convert",
        csv_path.to_str().unwrap(),
        "--out",
        xlsx_path.to_str().unwrap(),
    ]);
    assert!(xlsx_path.exists());

    let patched = run_cli_json(&[
        "sheet",
        "patch",
        xlsx_path.to_str().unwrap(),
        "--ops",
        r#"[{"op":"setCell","a1":"C3","raw":"=B3*3"},{"op":"addSheet","name":"Summary"}]"#,
    ]);
    assert_eq!(patched["applied"], 2);

    let verify_xlsx = run_cli_json(&["sheet", "verify", xlsx_path.to_str().unwrap()]);
    assert_eq!(verify_xlsx["ok"], true);

    let json_path = dir.join("budget.json");
    let _ = run_cli_json(&[
        "sheet",
        "convert",
        xlsx_path.to_str().unwrap(),
        "--out",
        json_path.to_str().unwrap(),
    ]);
    let exported_json: Value =
        serde_json::from_str(&std::fs::read_to_string(&json_path).unwrap()).unwrap();
    assert_eq!(exported_json["sheets"].as_array().unwrap().len(), 2);

    let tsv_path = dir.join("budget.tsv");
    std::fs::write(&tsv_path, "ColA\tColB\n10\t=A2+5\n").unwrap();
    let tsv_inspect = run_cli_json(&["sheet", "inspect", tsv_path.to_str().unwrap()]);
    assert_eq!(tsv_inspect["totalFormulas"], 1);
}

#[test]
fn doc_cli_supports_md_html_txt_docx_and_convert() {
    let dir = TempDir::new("doc");
    let md_path = dir.join("rfc.md");
    std::fs::write(
        &md_path,
        "# Architecture\n\nFirst paragraph.\n\n## Details\n\nSecond paragraph.\n",
    )
    .unwrap();

    let inspect = run_cli_json(&["doc", "inspect", md_path.to_str().unwrap(), "--detail", "full"]);
    assert_eq!(inspect["blockCount"], 4);
    assert_eq!(inspect["outline"].as_array().unwrap().len(), 2);

    let query = run_cli_json(&[
        "doc",
        "query",
        md_path.to_str().unwrap(),
        "--search",
        "Second",
        "--block-type",
        "paragraph",
    ]);
    assert_eq!(query["total"], 1);

    let verify = run_cli_json(&["doc", "verify", md_path.to_str().unwrap()]);
    assert_eq!(verify["ok"], true);

    // Convert md -> docx -> html -> txt -> json
    let docx_path = dir.join("rfc.docx");
    let _ = run_cli_json(&[
        "doc",
        "convert",
        md_path.to_str().unwrap(),
        "--out",
        docx_path.to_str().unwrap(),
    ]);
    assert!(docx_path.exists());

    let docx_patch = run_cli_json(&[
        "doc",
        "patch",
        docx_path.to_str().unwrap(),
        "--ops",
        r#"[{"op":"appendBlock","blockType":"paragraph","text":"Third paragraph."}]"#,
    ]);
    assert_eq!(docx_patch["applied"], 1);

    let html_path = dir.join("rfc.html");
    let _ = run_cli_json(&[
        "doc",
        "convert",
        docx_path.to_str().unwrap(),
        "--out",
        html_path.to_str().unwrap(),
    ]);
    let html_str = std::fs::read_to_string(&html_path).unwrap();
    assert!(html_str.contains("Third paragraph."));

    let json_path = dir.join("rfc.json");
    let _ = run_cli_json(&[
        "doc",
        "convert",
        html_path.to_str().unwrap(),
        "--out",
        json_path.to_str().unwrap(),
    ]);
    assert!(json_path.exists());

    let txt_path = dir.join("notes.txt");
    std::fs::write(&txt_path, "Plain line one.\n\nPlain line two.\n").unwrap();
    let txt_inspect = run_cli_json(&["doc", "inspect", txt_path.to_str().unwrap()]);
    assert_eq!(txt_inspect["blockCount"], 2);
}

#[test]
fn slides_cli_supports_pptx_inspect_patch_verify_render() {
    let dir = TempDir::new("slides");
    let pptx_path = dir.join("deck.pptx");
    let sdk = PresentationSdk::from_deck(SlideDeck {
        doc_id: 1,
        title: "Pitch".to_string(),
        revision: 1,
        pages: vec![SlidePage {
            id: 1,
            title: "OpenLark Office".to_string(),
            subtitle: "Pure Rust".to_string(),
            bullets: vec!["Fast".to_string(), "AI-Native".to_string()],
            accent_hex: "#1456F0".to_string(),
            notes: "Speaker note".to_string(),
            elements: Vec::new(),
        }],
    });
    std::fs::write(&pptx_path, sdk.to_pptx_bytes().unwrap()).unwrap();

    let inspect = run_cli_json(&["slides", "inspect", pptx_path.to_str().unwrap()]);
    assert_eq!(inspect["slideCount"], 1);

    let verify = run_cli_json(&["slides", "verify", pptx_path.to_str().unwrap()]);
    assert_eq!(verify["ok"], true);

    let patched = run_cli_json(&[
        "slides",
        "patch",
        pptx_path.to_str().unwrap(),
        "--ops",
        r#"[{"op":"addSlide","title":"Roadmap","bullets":["Q1","Q2"]}]"#,
    ]);
    assert_eq!(patched["applied"], 1);

    let render_out = run_cli(&["slides", "render", pptx_path.to_str().unwrap(), "--slide", "1"]);
    assert!(render_out.status.success());
    let svg = String::from_utf8_lossy(&render_out.stdout);
    assert!(svg.contains("<svg"));
    assert!(svg.contains("Roadmap"));

    let svg_file = dir.join("slide0.svg");
    let _ = run_cli_json(&[
        "slides",
        "render",
        pptx_path.to_str().unwrap(),
        "--slide",
        "0",
        "--out",
        svg_file.to_str().unwrap(),
    ]);
    assert!(std::fs::read_to_string(&svg_file).unwrap().contains("<svg"));
}

#[test]
fn board_cli_supports_mermaid_xmind_json_and_render() {
    let dir = TempDir::new("board");

    // 1. Mermaid (.mmd)
    let mmd_path = dir.join("arch.mmd");
    std::fs::write(&mmd_path, "flowchart TD\n  A[Client] --> B[Server]\n").unwrap();
    let mmd_inspect = run_cli_json(&["board", "inspect", mmd_path.to_str().unwrap()]);
    assert_eq!(mmd_inspect["nodeCount"], 2);
    assert_eq!(mmd_inspect["edgeCount"], 1);
    let mmd_verify = run_cli_json(&["board", "verify", mmd_path.to_str().unwrap()]);
    assert_eq!(mmd_verify["ok"], true);
    let mmd_render = run_cli(&["board", "render", mmd_path.to_str().unwrap()]);
    assert!(mmd_render.status.success());
    assert!(String::from_utf8_lossy(&mmd_render.stdout).contains("<svg"));

    // 2. XMind (.xmind)
    let xmind_path = dir.join("mind.xmind");
    let mind_board = BoardSdk::from_mermaid("Mind", "mindmap\n  root((OpenLark))\n    Sheet\n    Doc");
    std::fs::write(&xmind_path, mind_board.to_xmind_bytes().unwrap()).unwrap();
    let xmind_inspect = run_cli_json(&["board", "inspect", xmind_path.to_str().unwrap()]);
    assert!(xmind_inspect["mindTopicCount"].as_u64().unwrap() >= 3);
    let xmind_svg = dir.join("mind.svg");
    let _ = run_cli_json(&[
        "board",
        "render",
        xmind_path.to_str().unwrap(),
        "--out",
        xmind_svg.to_str().unwrap(),
    ]);
    assert!(std::fs::read_to_string(&xmind_svg).unwrap().contains("<svg"));

    // 3. JSON WhiteboardDoc (.json)
    let json_path = dir.join("wb.json");
    let wb = WhiteboardDoc {
        doc_id: 1,
        title: "Canvas".to_string(),
        revision: 1,
        nodes: vec![
            BoardNode {
                id: "n1".into(),
                label: "Idea".into(),
                x: 20.0,
                y: 20.0,
                w: 120.0,
                h: 50.0,
                color_hex: "#E8F1FF".into(),
                kind: "rect".into(),
            },
            BoardNode {
                id: "n2".into(),
                label: "Ship".into(),
                x: 220.0,
                y: 20.0,
                w: 120.0,
                h: 50.0,
                color_hex: "#E8F1FF".into(),
                kind: "rect".into(),
            },
        ],
        edges: vec![BoardEdge {
            from: "n1".into(),
            to: "n2".into(),
            label: "next".into(),
        }],
    };
    std::fs::write(&json_path, serde_json::to_string_pretty(&wb).unwrap()).unwrap();
    let wb_inspect = run_cli_json(&["board", "inspect", json_path.to_str().unwrap()]);
    assert_eq!(wb_inspect["nodeCount"], 2);
}

#[test]
fn base_cli_supports_json_and_csv() {
    let dir = TempDir::new("base");
    let csv_path = dir.join("crm.csv");
    std::fs::write(&csv_path, "Name,Value\nAcme,500\nBeta,300\n").unwrap();

    let csv_inspect = run_cli_json(&["base", "inspect", csv_path.to_str().unwrap()]);
    assert_eq!(csv_inspect["recordCount"], 2);

    let json_path = dir.join("crm.json");
    let snap = BaseSnapshot {
        name: "CRM".to_string(),
        tables: vec![BaseTableSchema {
            id: 1,
            base_id: 1,
            name: "Leads".to_string(),
            position: 0,
            is_default: true,
        }],
        fields: vec![BaseField {
            id: 1,
            table_id: 1,
            target_table_id: None,
            link_field_id: None,
            lookup_field_id: None,
            name: "Name".to_string(),
            field_type: FieldType::Text,
            is_primary: true,
            description: None,
            options: Vec::new(),
            option_colors: Vec::new(),
            formula: None,
            position: 0,
            multiple: false,
            default_value: None,
        }],
        views: Vec::new(),
        records: Vec::new(),
        dashboards: Vec::new(),
    };
    std::fs::write(&json_path, serde_json::to_string_pretty(&snap).unwrap()).unwrap();

    let patch_res = run_cli_json(&[
        "base",
        "patch",
        json_path.to_str().unwrap(),
        "--ops",
        r#"[{"op":"addRecord","tableId":1,"cells":{"1":"Globex"}}]"#,
    ]);
    assert_eq!(patch_res["applied"], 1);

    let query_res = run_cli_json(&[
        "base",
        "query",
        json_path.to_str().unwrap(),
        "--table",
        "1",
        "--search",
        "Globex",
    ]);
    assert_eq!(query_res["total"], 1);

    let verify_res = run_cli_json(&["base", "verify", json_path.to_str().unwrap()]);
    assert_eq!(verify_res["ok"], true);
}

#[test]
fn remote_cli_talks_to_embedded_openlark_server() {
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

    // Spawn CLI subprocesses in threads / sync while Tokio runtime drives the test server
    let health = run_cli_json(&["remote", "health", "--server", &server_url]);
    assert_eq!(health["ok"], true);

    let tools = run_cli_json(&["remote", "tools", "--server", &server_url]);
    assert!(!tools["tools"].as_array().unwrap().is_empty());

    let call = run_cli_json(&[
        "remote",
        "call",
        "--server",
        &server_url,
        "--tool",
        "doc_read",
        "--args",
        r#"{"docId":10}"#,
    ]);
    assert_eq!(call["ok"], true);

    // Env var OPENLARK_SERVER + GET /docs with default --prefix /api
    let get_out = Command::new(bin_path())
        .env("OPENLARK_SERVER", &server_url)
        .args(["remote", "get", "--path", "/docs"])
        .output()
        .unwrap();
    assert!(
        get_out.status.success(),
        "remote get failed: {}",
        String::from_utf8_lossy(&get_out.stderr)
    );
    let docs_val: Value = serde_json::from_slice(&get_out.stdout).unwrap();
    assert!(docs_val["docs"].is_array());

    // POST /api/docs
    let created = run_cli_json(&[
        "remote",
        "post",
        "--server",
        &server_url,
        "--path",
        "/api/docs",
        "--body",
        r#"{"title":"Remote CLI Doc","kind":"doc"}"#,
    ]);
    assert_eq!(created["title"], "Remote CLI Doc");

    handle.abort();
}

#[test]
fn bench_cli_passes_all_slas() {
    let val = run_cli_json(&["bench"]);
    assert_eq!(val["ok"], true);
    let benches = val["benchmarks"].as_array().unwrap();
    assert_eq!(benches.len(), 3);
    for b in benches {
        assert_eq!(b["passed"], true, "benchmark failed SLA: {b}");
    }
}

#[test]
fn remote_missing_server_fails_cleanly() {
    let out = Command::new(bin_path())
        .env_remove("OPENLARK_SERVER")
        .args(["remote", "health"])
        .output()
        .unwrap();
    assert!(!out.status.success());
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(stderr.starts_with("openlark: "));
    assert!(stderr.contains("OPENLARK_SERVER"));
}

#[test]
fn backup_and_restore_cli_roundtrip() {
    let dir = TempDir::new("backup_restore");
    let src_db = dir.join("source.db");
    let archive = dir.join("openlark-backup.tar.gz");
    let dst_db = dir.join("restored.db");

    {
        let state = AppState::new_with_persistence(Some(src_db.clone()), false);
        assert!(!state.db.load_snapshot().unwrap().docs.is_empty());
    }

    let backup_json = run_cli_json(&[
        "backup",
        "--data-file",
        src_db.to_str().unwrap(),
        "--out",
        archive.to_str().unwrap(),
    ]);
    assert_eq!(backup_json["version"], 1);
    assert!(!backup_json["tables"].as_array().unwrap().is_empty());
    assert!(archive.exists());

    let restore_json = run_cli_json(&[
        "restore",
        "--data-file",
        dst_db.to_str().unwrap(),
        "--archive",
        archive.to_str().unwrap(),
    ]);
    assert_eq!(restore_json["sha256"], backup_json["sha256"]);

    let restored_state = AppState::new_with_persistence(Some(dst_db), false);
    assert!(!restored_state.db.load_snapshot().unwrap().docs.is_empty());
}
