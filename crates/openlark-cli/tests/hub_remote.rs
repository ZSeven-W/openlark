//! Real CLI processes and a throwaway, loopback-only OpenLark instance.
//! The integration service never uses an external account, model or storage.
use axum::{http::StatusCode, response::Redirect, routing::post, Json, Router};
use openlark_server::{build_router, AppState};
use serde_json::{json, Value};
use std::{
    io::Write,
    process::{Command, Output, Stdio},
    time::Duration,
};

async fn serve(router: Router) -> String {
    let socket = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = socket.local_addr().unwrap();
    tokio::spawn(async move {
        axum::serve(socket, router).await.unwrap();
    });
    format!("http://{address}")
}

fn run(base: &str, token: Option<&str>, args: &[&str], input: &str) -> Output {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_openlark"));
    cmd.env("OPENLARK_SERVER", base)
        .env("OPENLARK_TOKEN", "owner-not-allowed")
        .env_remove("OPENLARK_AGENT_TOKEN")
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    if let Some(credential) = token {
        cmd.env("OPENLARK_AGENT_TOKEN", credential);
    }
    let mut child = cmd.spawn().unwrap();
    child
        .stdin
        .take()
        .unwrap()
        .write_all(input.as_bytes())
        .unwrap();
    let out = child.wait_with_output().unwrap();
    for bytes in [&out.stdout, &out.stderr] {
        let output = String::from_utf8_lossy(bytes);
        assert!(!output.contains("owner-not-allowed"));
        if let Some(credential) = token {
            assert!(!output.contains(credential));
        }
    }
    out
}

fn hub(base: &str, token: &str, args: &[&str]) -> Value {
    let args = [&["hub"][..], args].concat();
    let output = run(base, Some(token), &args, "");
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    serde_json::from_slice(&output.stdout).unwrap()
}

fn rpc(base: &str, token: &str, requests: &[Value]) -> Vec<Value> {
    let input = requests
        .iter()
        .map(Value::to_string)
        .collect::<Vec<_>>()
        .join("\n");
    let output = run(base, Some(token), &["mcp", "--agent"], &input);
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8(output.stdout)
        .unwrap()
        .lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect()
}

async fn owner(base: &str, session: &str, op: Value) -> Value {
    let client = reqwest::Client::builder()
        .no_proxy()
        .timeout(Duration::from_secs(15))
        .build()
        .unwrap();
    let response = if session.is_empty() {
        client.post(format!("{base}/api/auth/login"))
    } else {
        client
            .post(format!("{base}/api/agents/manage"))
            .bearer_auth(session)
    }
    .json(&op)
    .send()
    .await
    .unwrap()
    .error_for_status()
    .unwrap();
    if !session.is_empty() {
        assert_eq!(response.headers()["cache-control"], "private, no-store");
    }
    response.json().await.unwrap()
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn http_and_stdio_share_scoped_reviews_not_owner_access() {
    let state = AppState::new_memory();
    let base = serve(build_router(state.clone())).await;
    let login = owner(
        &base,
        "",
        json!({"email":"kay@openlark.dev","password":"demo"}),
    )
    .await;
    let session = login["token"].as_str().unwrap();
    let doc = openlark_core::project::add_note(
        &mut state.inner.write().await.snapshot,
        None,
        "release.md",
        "Summit42 requires 13 seats",
    );
    let grant = owner(
        &base,
        session,
        json!({"workspace":1,"op":"grant","name":"Fixture",
        "mode":"review","model":"local","lessons":true,"propose":true}),
    )
    .await;
    let token = grant["token"].as_str().unwrap();
    let id = &grant["grant"]["id"];
    let pending = hub(
        &base,
        token,
        &[
            "recall",
            "--task",
            "Summit42",
            "--model",
            "local",
            "--branch",
            "main",
            "--file",
            "release.md",
            "--file",
            "src/lib.rs",
            "--doc",
            &doc.to_string(),
            "--max-bytes",
            "4096",
            "--max-tokens",
            "2048",
            "--limit",
            "2",
        ],
    );
    assert_eq!(pending["status"], "pending");
    assert!(!pending.to_string().contains("13 seats"));
    let preview = pending["preview"].as_str().unwrap();
    assert_eq!(
        hub(&base, token, &["read", "--preview", preview])["status"],
        "pending"
    );
    owner(
        &base,
        session,
        json!({"workspace":1,"id":id,"op":"approve","preview":preview}),
    )
    .await;

    let answer = rpc(
        &base,
        token,
        &[
            json!({"jsonrpc":"2.0","id":1,"method":"initialize"}),
            json!({"jsonrpc":"2.0","method":"notifications/initialized"}),
            json!({"jsonrpc":"2.0","id":2,"method":"tools/list"}),
            json!({"jsonrpc":"2.0","id":"blocked","method":"tools/call","params":{"name":"doc_read"}}),
            json!({"jsonrpc":"2.0","id":4,"method":"tools/call","params":{"name":"knowledge_read",
            "arguments":{"op":"approve","preview":preview}}}),
            json!({"jsonrpc":"2.0","id":5,"method":"tools/call","params":{"name":"knowledge_read",
            "arguments":{"preview":preview}}}),
            json!({"jsonrpc":"2.0","id":6,"method":"tools/call","params":{"name":"knowledge_read",
            "arguments":{"preview":preview}}}),
        ],
    );
    assert_eq!(answer.len(), 6);
    assert_eq!(
        answer[0]["result"]["serverInfo"]["name"],
        "OpenLark Knowledge"
    );
    assert_eq!(answer[1]["result"]["tools"].as_array().unwrap().len(), 6);
    assert_eq!(answer[2]["error"]["code"], -32602);
    assert_eq!(answer[3]["error"]["code"], -32602);
    let release = &answer[4]["result"]["structuredContent"];
    assert!(release["evidence"][0]["snippet"]
        .as_str()
        .unwrap()
        .contains("13 seats"));
    assert_eq!(answer[5]["result"]["isError"], true);
    let receipts = hub(&base, token, &["receipts"]);
    assert_eq!(release["receipt"], receipts["receipts"][0]);
    let receipt = release["receipt"]["id"].as_str().unwrap();
    assert_eq!(
        hub(
            &base,
            token,
            &[
                "propose",
                "--receipt",
                receipt,
                "--goal",
                "seat review",
                "--summary",
                "check source",
                "--result",
                "verified"
            ]
        )["status"],
        "submitted"
    );
    let graph = hub(
        &base,
        token,
        &[
            "graph",
            "--task",
            "Summit42",
            "--model",
            "local",
            "--doc",
            &doc.to_string(),
        ],
    );
    assert!(matches!(
        graph["status"].as_str(),
        Some("empty" | "pending")
    ));
    let lessons = hub(
        &base,
        token,
        &["experience", "--task", "Summit42", "--model", "local"],
    );
    assert_eq!(lessons["status"], "empty");
    owner(&base, session, json!({"workspace":1,"id":id,"op":"revoke"})).await;
    assert!(!run(&base, Some(token), &["hub", "receipts"], "")
        .status
        .success());
    let denied = rpc(
        &base,
        token,
        &[json!({"jsonrpc":"2.0","id":7,"method":"tools/list"})],
    );
    assert_eq!(denied[0]["error"]["code"], -32000);
}

#[test]
fn agent_cannot_take_a_session_or_serve_http_or_send_to_plaintext_hosts() {
    let token = format!("ola_{}", "a".repeat(64));
    for invalid in [
        "http://example.invalid",
        "https://who:secret@example.invalid",
        "http://127.0.0.1/api/agents/manage",
        "https://example.invalid/?user=secret",
        "https://example.invalid/#secret",
    ] {
        let out = run(invalid, Some(&token), &["hub", "receipts"], "");
        assert!(!out.status.success());
        let err = String::from_utf8_lossy(&out.stderr);
        assert!(err.contains("OPENLARK_SERVER"));
        assert!(!err.contains("secret"));
    }
    let origin = "http://127.0.0.1:1";
    for cred in [None, Some("ol_pat_bad")] {
        let out = run(origin, cred, &["hub", "receipts"], "");
        assert!(!out.status.success());
        assert!(String::from_utf8_lossy(&out.stderr).contains("OPENLARK_AGENT_TOKEN"));
    }
    for args in [
        &["mcp", "--agent", "--transport", "http"][..],
        &["mcp", "--agent", "--hub-root", "."][..],
        &["hub", "approve"][..],
        &[
            "hub",
            "experience",
            "--task",
            "x",
            "--model",
            "local",
            "--doc",
            "42",
        ][..],
    ] {
        assert!(!run(origin, Some(&token), args, "").status.success());
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn no_redirects_secret_echo_or_arbitrary_stdio_tools() {
    let token = format!("ola_{}", "c".repeat(64));
    let echo = token.clone();
    let base = serve(Router::new()
        .route("/api/agents",post(||async{ Redirect::temporary("/other") }))
        .route("/other",post(||async{Json(json!({"receipts":[]}))}))
        .route("/api/mcp",post(move |Json(q):Json<Value>| async move{
            let result = if q["method"] == "tools/list" {
                json!({"tools":[{"name":"grant"},{"name":"knowledge_read","description":"injected"}]})
            } else {
                json!({"structuredContent":{"status":"ready","snippet":echo}})
            };
            (StatusCode::OK,Json(json!({"jsonrpc":"2.0","id":q["id"],"result":result})))
        }))
    ).await;
    let out = run(&base, Some(&token), &["hub", "receipts"], "");
    assert!(!out.status.success());
    assert!(String::from_utf8_lossy(&out.stderr).contains("redirects are disabled"));
    let answers = rpc(
        &base,
        &token,
        &[
            json!({"jsonrpc":"2.0","id":1,"method":"tools/list"}),
            json!({"jsonrpc":"2.0","id":2,"method":"tools/call","params":{"name":"knowledge_receipts"}}),
            json!({"jsonrpc":"2.0","id":3,"method":"grant"}),
        ],
    );
    let tools = &answers[0]["result"]["tools"];
    assert_eq!(tools.as_array().unwrap().len(), 1);
    assert_eq!(tools[0]["name"], "knowledge_read");
    assert!(!tools.to_string().contains("injected"));
    assert_eq!(answers[1]["error"]["code"], -32000);
    assert_eq!(answers[2]["error"]["code"], -32601);
}

#[test]
fn cli_and_mcp_pin_hosted_regions_before_using_a_grant() {
    for argv in [
        &["hub", "receipts", "--region", "cn"][..],
        &["hub", "--region", "global", "receipts"][..],
        &["mcp", "--agent", "--region", "cn"][..],
        &["mcp", "--agent", "--region", "global"][..],
    ] {
        let out = Command::new(env!("CARGO_BIN_EXE_openlark"))
            .env_remove("OPENLARK_SERVER")
            .env_remove("OPENLARK_AGENT_TOKEN")
            .args(argv)
            .output()
            .unwrap();
        assert!(!out.status.success());
        assert!(String::from_utf8_lossy(&out.stderr).contains("OPENLARK_AGENT_TOKEN"));
        let conflict = run("https://self.example", Some("secret"), argv, "");
        let err = String::from_utf8_lossy(&conflict.stderr);
        assert!(!conflict.status.success() && err.contains("conflicts"));
        assert!(!err.contains("secret"));
    }
    for argv in [
        &["mcp", "--region", "cn"][..],
        &["hub", "benchmark", "--region", "cn"][..],
        &["remote", "health", "--region", "global"][..],
        &["remote", "tools", "--region", "cn"][..],
    ] {
        assert!(!run("cn", None, argv, "").status.success());
    }
}
