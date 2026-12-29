use super::*;
use crate::{hosted, project};

fn fixture() -> WorkspaceSnapshot {
    let mut s = hosted::workspace(None, "Owner".into(), "2026-01-01".into());
    project::add_note(&mut s, None, "event.md", "Summit42 confirmed 13 seats");
    project::add_note(&mut s, None, "private.md", "Summit42 limited document");
    s
}
fn owner(s: &WorkspaceSnapshot) -> Scope<'_> {
    Scope {
        snapshot: s,
        workspace: 1,
        owner: true,
        allowed: s.docs.iter().map(|d| d.id).collect(),
        now: 1_000,
    }
}
fn grant(scope: &Scope<'_>, mode: Mode, name: &str) -> Grant {
    Grant::issue(
        scope,
        name.into(),
        OwnerOp::Grant {
            name: name.into(),
            model: "test".into(),
            notebook: String::new(),
            mode,
            days: 2,
            propose: false,
            lessons: false,
        },
    )
    .unwrap()
}
fn query() -> Query {
    Query {
        task: "Summit42".into(),
        model: "test".into(),
        files: vec!["event.md".into()],
        ..Query::default()
    }
}
fn recall(g: &mut Grant, s: &Scope<'_>) -> Value {
    g.client(s, ClientOp::Recall { query: query() }).unwrap()
}
fn open(ticket: &str) -> ClientOp {
    ClientOp::Read {
        preview: ticket.to_owned(),
    }
}
fn permit(ticket: &str) -> OwnerOp {
    OwnerOp::Approve {
        preview: ticket.to_owned(),
        selected: Default::default(),
    }
}

#[test]
fn preview_is_single_use_and_never_escapes_its_grant() {
    let s = fixture();
    let scope = owner(&s);
    let mut a = grant(&scope, Mode::Review, "one");
    let mut b = grant(&scope, Mode::Review, "two");
    let preview = recall(&mut a, &scope);
    let ticket = preview["preview"].as_str().unwrap();
    assert_eq!(preview["status"], "pending");
    assert!(!preview.to_string().contains("seats"));
    assert_eq!(a.client(&scope, open(ticket)).unwrap()["status"], "pending");
    assert_eq!(b.client(&scope, open(ticket)), Err(Fault::Missing));
    let detail = a.manage(&scope, OwnerOp::Inspect).unwrap();
    assert!(detail["pending"][0]["evidence"][0]["snippet"]
        .as_str()
        .unwrap()
        .contains("seats"));
    a.manage(&scope, permit(ticket)).unwrap();
    let answer = a.client(&scope, open(ticket)).unwrap();
    assert_eq!(answer["status"], "ready");
    assert_eq!(a.client(&scope, open(ticket)), Err(Fault::Missing));
    assert!(!serde_json::to_string(&a).unwrap().contains("seats"));
    assert_eq!(
        a.client(&scope, ClientOp::Receipts).unwrap()["receipts"][0],
        answer["receipt"]
    );
    assert_eq!(
        b.client(&scope, ClientOp::Receipts).unwrap()["receipts"],
        json!([])
    );
}

#[test]
fn changed_source_revoked_recipient_and_expired_grant_cannot_redeem() {
    let s = fixture();
    let scope = owner(&s);
    let mut a = grant(&scope, Mode::Review, "one");
    let mut b = grant(&scope, Mode::Auto, "two");
    let id = recall(&mut a, &scope)["preview"]
        .as_str()
        .unwrap()
        .to_string();
    a.manage(&scope, permit(&id)).unwrap();
    let mut edited = s.clone();
    edited.doc_contents[0].markdown = "Summit42 confirmed 14 seats".into();
    assert_eq!(a.client(&owner(&edited), open(&id)), Err(Fault::Stale));
    let mut narrowed = owner(&s);
    narrowed.owner = false;
    narrowed.allowed.remove(&s.docs[0].id);
    assert_eq!(a.client(&narrowed, open(&id)), Err(Fault::Stale));
    a.manage(&scope, OwnerOp::Revoke).unwrap();
    assert_eq!(a.client(&scope, open(&id)), Err(Fault::Denied));
    assert_eq!(recall(&mut b, &scope)["status"], "ready");
    let mut expired = owner(&s);
    expired.now = b.expires;
    assert_eq!(b.client(&expired, ClientOp::Receipts), Err(Fault::Denied));
}

#[test]
fn manual_approval_is_nonempty_and_releases_only_selected_rows() {
    let s = fixture();
    let scope = owner(&s);
    let mut g = grant(&scope, Mode::Manual, "manual");
    let id = recall(&mut g, &scope)["preview"]
        .as_str()
        .unwrap()
        .to_string();
    assert_eq!(g.manage(&scope, permit(&id)), Err(Fault::BadRequest));
    let rows = g.manage(&scope, OwnerOp::Inspect).unwrap()["pending"][0]["evidence"].clone();
    assert_eq!(rows.as_array().unwrap().len(), 2);
    let selected = rows[0]["id"].as_str().unwrap().to_string();
    g.manage(
        &scope,
        OwnerOp::Approve {
            preview: id.clone(),
            selected: [selected].into_iter().collect(),
        },
    )
    .unwrap();
    let answer = g.client(&scope, open(&id)).unwrap();
    assert_eq!(answer["evidence"], json!([rows[0]]));
    assert!(!answer.to_string().contains("limited document"));
}

#[test]
fn acl_before_ranking_budget_and_cross_client_parity() {
    let s = fixture();
    let mut scope = owner(&s);
    scope.owner = false;
    scope.allowed.remove(&s.docs[1].id);
    let mut a = grant(&scope, Mode::Auto, "A");
    let mut b = grant(&scope, Mode::Auto, "B");
    let http = recall(&mut a, &scope);
    assert_eq!(http["evidence"].as_array().unwrap().len(), 1);
    assert!(!http.to_string().contains("limited document"));
    let rpc=Wire::parse(json!({"jsonrpc":"2.0","id":9,"method":"tools/call","params":{"name":"knowledge_recall","arguments":query()}})).unwrap().run(&mut b,&scope).unwrap();
    assert_eq!(
        http["receipt"]["evidence"],
        rpc["result"]["structuredContent"]["receipt"]["evidence"]
    );
    assert_ne!(
        http["receipt"]["id"],
        rpc["result"]["structuredContent"]["receipt"]["id"]
    );
    let mut q = query();
    q.max_bytes = Some(12);
    assert_eq!(
        a.client(&scope, ClientOp::Recall { query: q }).unwrap()["status"],
        "empty"
    );
    let mut q = query();
    q.max_tokens = Some(12);
    assert_eq!(
        a.client(&scope, ClientOp::Recall { query: q }).unwrap()["status"],
        "empty"
    );
    let mut q = query();
    q.docs.insert(s.docs[1].id);
    assert_eq!(
        a.client(&scope, ClientOp::Recall { query: q }),
        Err(Fault::Denied)
    );
    let mut q = query();
    q.model = "unapproved".into();
    assert_eq!(
        a.client(&scope, ClientOp::Recall { query: q }),
        Err(Fault::Denied)
    );
}

#[test]
fn proposals_are_opt_in_redacted_and_idempotent() {
    let s = fixture();
    let scope = owner(&s);
    let mut g = grant(&scope, Mode::Auto, "proposal");
    let id = recall(&mut g, &scope)["receipt"]["id"]
        .as_str()
        .unwrap()
        .to_owned();
    let proposal = Proposal {
        receipt: id,
        goal: "summit".into(),
        summary: "use estimates".into(),
        result: "validated".into(),
    };
    assert_eq!(
        g.client(
            &scope,
            ClientOp::Propose {
                proposal: proposal.clone()
            }
        ),
        Err(Fault::Denied)
    );
    assert_eq!(
        g.client(&scope, ClientOp::Experience { query: query() }),
        Err(Fault::Denied)
    );
    g.propose = true;
    for _ in 0..2 {
        let reply = g
            .client(
                &scope,
                ClientOp::Propose {
                    proposal: proposal.clone(),
                },
            )
            .unwrap();
        assert_eq!(reply["status"], "submitted");
    }
    assert_eq!(g.proposals.len(), 1);
    let mut invalid = proposal.clone();
    invalid.receipt = "not-my-receipt".into();
    assert_eq!(
        g.client(&scope, ClientOp::Propose { proposal: invalid }),
        Err(Fault::Missing)
    );
    let mut invalid = proposal;
    invalid.result = "Bearer fakecredential".into();
    assert_eq!(
        g.client(&scope, ClientOp::Propose { proposal: invalid }),
        Err(Fault::BadRequest)
    );
}

#[test]
fn graph_expansion_follows_authorized_links_and_never_resurrects_hidden_neighbors() {
    let mut s = fixture();
    s.doc_contents[0].markdown = "Summit42 calls ship_gate()".into();
    s.doc_contents[1].markdown = "fn ship_gate() validates the owner".into();
    let mut scope = owner(&s);
    let mut grant = grant(&scope, Mode::Auto, "graph");
    let payload = json!({"op":"query_graph","query":{"task":"Summit42","model":"test"}});
    let result = Wire::parse(payload.clone())
        .unwrap()
        .run(&mut grant, &scope)
        .unwrap();
    assert!(result["evidence"]
        .as_array()
        .unwrap()
        .iter()
        .any(|e| e["docId"] == s.docs[1].id));
    scope.owner = false;
    scope.allowed.remove(&s.docs[1].id);
    let result = Wire::parse(payload)
        .unwrap()
        .run(&mut grant, &scope)
        .unwrap();
    assert_eq!(result["evidence"].as_array().unwrap().len(), 1);
    assert!(!result.to_string().contains("validates the owner"));
}

#[test]
fn protocol_scopes_document_filters_and_keeps_lesson_access_separate() {
    let s = fixture();
    let scope = owner(&s);
    let mut g = grant(&scope, Mode::Auto, "reader");
    g.lessons = true;
    let list = rpc(
        &mut g,
        &scope,
        json!({"jsonrpc":"2.0","id":1,"method":"tools/list"}),
    );
    let tools = list["result"]["tools"].as_array().unwrap();
    assert_eq!(tools.len(), 6);
    for name in [
        "knowledge_recall",
        "knowledge_graph",
        "knowledge_experience",
    ] {
        let schema = &tools.iter().find(|t| t["name"] == name).unwrap()["inputSchema"];
        assert_eq!(schema["additionalProperties"], false);
        assert_eq!(schema["required"], json!(["task", "model"]));
        for key in [
            "task",
            "model",
            "branch",
            "files",
            "limit",
            "maxBytes",
            "maxTokens",
        ] {
            assert!(schema["properties"][key].is_object());
        }
        let allowed = name != "knowledge_experience";
        assert_eq!(schema["properties"]["docs"].is_object(), allowed);
        let call = rpc(
            &mut g,
            &scope,
            json!({"jsonrpc":"2.0","id":2,"method":"tools/call",
            "params":{"name":name,"arguments":{"task":"Summit42","model":"test",
            "docs":[s.docs[0].id],"branch":"main","files":["event.md"],
            "limit":3,"maxBytes":4096,"maxTokens":2048}}}),
        );
        assert_eq!(call["result"]["structuredContent"].is_object(), allowed);
        assert_eq!(call["result"]["isError"] == true, !allowed);
        assert!(!call.to_string().contains("limited document"));
    }
}
