use super::*;
use jian_ui::{Modifiers, MouseButton, WgpuWindowHost};

fn click(host: &mut WgpuWindowHost, id: &'static str) {
    gesture(host, id, 0.)
}
fn gesture(host: &mut WgpuWindowHost, id: &'static str, delta: f32) {
    let _ = host.render_scene();
    let r = host.window().element_bounds(&id.into()).expect(id);
    let point = r.origin + r.size * 0.5;
    host.mouse_move(point, Modifiers::empty());
    host.mouse_down(point, MouseButton::Left, Modifiers::empty(), 1);
    let mut end = point;
    end.x += delta;
    host.mouse_move(end, Modifiers::empty());
    host.mouse_up(end, MouseButton::Left, Modifiers::empty());
    let _ = host.render_scene();
}

fn scene() -> (WgpuWindowHost, Entity<View>) {
    let mut host = WgpuWindowHost::new_scene_only(1400, 1480, 1.);
    let mut snapshot =
        openlark_core::hosted::workspace(None, "Release".into(), "2026-03-10".into());
    project::add_note(
        &mut snapshot,
        None,
        "Meeting",
        "人数：800人\nPRIVATE-PARAGRAPH",
    );
    let view = View::spawn_initial(host.app_mut(), None, Some(snapshot));
    host.mount_root_view(&view);
    host.update_entity(&view, |v, c| v.go_project("automation", c));
    (host, view)
}

#[test]
fn project_ui_select_review_write_and_revert() {
    let (mut host, view) = scene();
    click(&mut host, "automation-doc-1");
    click(&mut host, "automation-excerpt-0");
    host.update_entity(&view, |v, c| {
        assert_eq!(v.workbench.automation.picked.len(), 1);
        v.workbench.set("automation-command", "修改人数到 1200 人");
        c.notify();
    });
    click(&mut host, "automation-draft");
    assert!(host.read_entity(&view, |v| v.workbench.automation.proposal.is_some()));
    click(&mut host, "automation-apply-top");
    host.read_entity(&view, |v| {
        assert_eq!(v.snapshot.bases.len(), 1);
        assert_eq!(v.snapshot.slides.len(), 1);
        assert_eq!(v.snapshot.doc_contents.len(), 3);
        assert!(v.snapshot.doc_contents[0].markdown.contains("1200人"));
    });
    click(&mut host, "automation-undo");
    host.read_entity(&view, |v| {
        assert_eq!(v.snapshot.docs.iter().filter(|d| !d.trashed).count(), 1);
        assert_eq!(
            v.snapshot.doc_contents[0].markdown,
            "人数：800人\nPRIVATE-PARAGRAPH"
        );
    });
    for tab in [
        "automation-tab-2",
        "automation-tab-3",
        "automation-tab-4",
        "automation-tab-5",
        "automation-tab-6",
    ] {
        click(&mut host, tab);
    }
}

#[test]
fn selected_meeting_line_creates_and_checks_a_real_task() {
    let (mut host, view) = scene();
    click(&mut host, "automation-doc-1");
    click(&mut host, "automation-excerpt-0");
    click(&mut host, "automation-tab-3");
    host.update_entity(&view, |v, c| {
        v.workbench.set("automation-owner", "Ada");
        v.workbench.set("automation-due", "2026-05-10");
        c.notify();
    });
    click(&mut host, "automation-make-0");
    host.read_entity(&view, |v| {
        assert_eq!(v.snapshot.bases[0].records[0].owner, "Ada");
        assert_eq!(v.snapshot.bases[0].records[0].due_date, "2026-05-10");
    });
    click(&mut host, "automation-done-2/1");
    assert!(host.read_entity(&view, |v| v.snapshot.doc_contents[0]
        .markdown
        .contains("- [x] 人数：800人")));
}

#[cfg(all(not(target_arch = "wasm32"), feature = "native-http"))]
#[tokio::test]
async fn approved_local_route_sends_only_reviewed_content() {
    use crate::views::knowledge_model::ModelConfig;
    use axum::{routing::post, Json, Router};
    use serde_json::{json, Value};
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::Arc;
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}/v1", listener.local_addr().unwrap());
    let count = Arc::new(AtomicUsize::new(0));
    let seen = count.clone();
    let service=Router::new().route("/v1/chat/completions",post(move|Json(data):Json<Value>|async move{
        assert_eq!(data["model"],"loopback-test");
        assert!(!data.to_string().contains("800"));
        assert!(!data.to_string().contains("PRIVATE-PARAGRAPH"));
        assert!(data["messages"][1]["content"].as_str().unwrap().contains("redacted note"));
        seen.fetch_add(1,Ordering::SeqCst);
        Json(json!({"choices":[{"message":{"content":"[{\"kind\":\"brief\",\"source\":1,\"text\":\"Prepared\"}]"}}]}))
    }));
    let task = tokio::spawn(async move { axum::serve(listener, service).await.unwrap() });
    let (mut host, view) = scene();
    click(&mut host, "automation-doc-1");
    click(&mut host, "automation-excerpt-0");
    click(&mut host, "automation-draft");
    host.update_entity(&view, |v, c| {
        v.knowledge_model.config = Some(ModelConfig {
            api_base_url: url,
            api_key: "fixture-key".into(),
            model: "loopback-test".into(),
            ..Default::default()
        });
        c.notify();
    });
    click(&mut host, "automation-tab-2");
    click(&mut host, "automation-remote");
    assert!(host.read_entity(&view, |v| v
        .workbench
        .automation
        .route
        .values()
        .all(|mode| matches!(mode, routing::Route::Search))));
    click(&mut host, "automation-local");
    click(&mut host, "automation-fill");
    host.update_entity(&view, |v, c| {
        v.workbench.set("automation-redact-0", "redacted note");
        c.notify()
    });
    click(&mut host, "automation-consent");
    assert_eq!(count.load(Ordering::SeqCst), 0);
    click(&mut host, "automation-search-only");
    assert!(host.read_entity(&view, |v| v.workbench.automation.consent.is_none()));
    click(&mut host, "automation-local");
    click(&mut host, "automation-consent");
    click(&mut host, "automation-send");
    for _ in 0..120 {
        if host.update_entity(&view, poll) {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(20)).await;
    }
    assert_eq!(count.load(Ordering::SeqCst), 1);
    host.read_entity(&view, |v| {
        let rows = &v.workbench.automation.proposal.as_ref().unwrap().cards;
        assert!(rows[0].generated && !rows[0].accepted);
        assert_eq!(v.snapshot.docs.len(), 1);
        assert!(!serde_json::to_string(&v.snapshot)
            .unwrap()
            .contains("fixture-key"));
    });
    task.abort();
}

#[test]
fn drag_schedule_template_and_weekly() {
    let mut host = WgpuWindowHost::new_scene_only(1440, 1630, 1.);
    let mut snapshot = openlark_core::hosted::workspace(None, "Test".into(), "2001-01-01".into());
    project::add_note(
        &mut snapshot,
        None,
        "Review",
        "- [ ] Prepare slides\n- [ ] Review slides",
    );
    let sc = a::Scope::root(1);
    let lines = a::sources(&snapshot, sc, 1, "", 0, 2);
    for (i, source) in lines.iter().enumerate() {
        let input = a::Assignment {
            owner: "Owner".into(),
            due: format!("2001-01-0{}", i + 1),
            board: (i == 1).then_some(2),
            ..a::Assignment::default()
        };
        a::task_from_note(&mut snapshot, sc, source, input).unwrap();
    }
    let view = View::spawn_initial(host.app_mut(), None, Some(snapshot));
    host.mount_root_view(&view);
    host.update_entity(&view, |v, c| v.go_project("automation", c));
    click(&mut host, "automation-tab-4");
    click(&mut host, "automation-mile-2/2");
    click(&mut host, "automation-dep-2/1");
    click(&mut host, "automation-mile-2/1");
    gesture(&mut host, "automation-drag", 40.);
    host.read_entity(&view, |v| {
        assert_eq!(v.snapshot.bases[0].records[0].due_date, "2001-01-01")
    });
    click(&mut host, "automation-reschedule");
    host.read_entity(&view, |v| {
        assert_eq!(v.snapshot.bases[0].records[0].due_date, "2001-01-03");
        assert_eq!(v.snapshot.bases[0].records[1].due_date, "2001-01-04");
    });
    click(&mut host, "automation-tab-6");
    click(&mut host, "automation-inbox-pick-0");
    click(&mut host, "automation-next-day");
    assert_eq!(
        host.read_entity(&view, |v| a::Ledger::read(&v.snapshot)
            .unwrap()
            .deferred
            .len()),
        1
    );
    click(&mut host, "automation-tab-5");
    click(&mut host, "automation-automatic");
    click(&mut host, "automation-preview-week");
    click(&mut host, "automation-weekly-save");
    assert_eq!(
        host.read_entity(&view, |v| a::Ledger::read(&v.snapshot)
            .unwrap()
            .reports
            .len()),
        1
    );
    host.update_entity(&view, |v, c| {
        v.go_project("automation", c);
        v.workbench.set("automation-template-name", "Blueprint");
        v.workbench.set("automation-new-folder", "Next")
    });
    click(&mut host, "automation-tab-5");
    click(&mut host, "automation-template-1");
    click(&mut host, "automation-template-2");
    click(&mut host, "automation-save-template");
    click(&mut host, "automation-use-0");
    host.read_entity(&view, |v| {
        assert_eq!(v.snapshot.bases.len(), 2);
        assert_eq!(v.snapshot.bases[1].records.len(), 2);
        assert!(v.snapshot.bases[1]
            .records
            .iter()
            .all(|r| r.owner.is_empty()));
        assert_eq!(a::Ledger::read(&v.snapshot).unwrap().recurring.len(), 1);
    });
}
