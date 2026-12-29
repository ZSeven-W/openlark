use super::*;
use jian_ui::TestAppContext;
use openlark_core::hosted;

fn click(cx: &mut TestAppContext, key: &str) {
    let bounds = cx
        .render_frame()
        .unwrap()
        .bounds(key.to_owned())
        .unwrap_or_else(|| panic!("missing {key}"));
    let point = bounds.origin + bounds.size * 0.5;
    assert!(cx.click(point.x, point.y), "click {key} at {point:?}");
    cx.render_frame().unwrap();
}

#[test]
fn reviewed_path_transfers_metadata_only_and_exclusion_invalidates_it() {
    let mut cx = TestAppContext::new(1280., 1740.);
    let s = hosted::workspace(None, "QA".into(), "2026-02-01".into());
    let v = View::spawn_initial(&mut cx.app, None, Some(s.clone()));
    cx.mount_root_view(&v);
    v.update(&mut cx.app, |v, c| v.go_project("codegraph", c));
    click(&mut cx, "cg-folder");
    v.update(&mut cx.app,|v,c|{
        let job=v.workbench.take().unwrap();
        assert_eq!(job.area,"codegraph");
        assert_eq!(job.op,"folder");
        let batch=json!({"repo":"repo","branch":"feature","commit":"abc1234","working":true,"files":[
            {"path":"src/private.rs","body":"fn private_counter() {}"},
            {"path":"src/lib.rs","body":"pub fn check() { let _ = \"private text\"; }\npub fn send() { check(); }"}
        ]});
        v.finish_project(job.id,Ok(batch),c);
        assert_eq!(v.workbench.codegraph.graph.nodes.iter().filter(|n|n.kind==Kind::Function).count(),3);
        assert!(v.workbench.evidence.is_empty());
    });
    let panel = cx.render_frame().unwrap();
    assert!(panel.bounds("cg-graph").is_some());
    let edge = v
        .read(&cx.app)
        .workbench
        .codegraph
        .graph
        .edges
        .iter()
        .position(|e| e.relation == Relation::Calls)
        .unwrap();
    click(&mut cx, &format!("cg-follow-{edge}"));
    assert!(v.read(&cx.app).workbench.evidence.is_empty());
    click(&mut cx, "cg-study");
    v.update(&mut cx.app, |v, c| {
        assert_eq!(v.workbench.section, "studio");
        let proof = v.workbench.evidence[0].clone();
        assert!(v.workbench.codegraph.current(&proof));
        assert!(!proof.snippet.contains("private text"));
        assert_eq!(proof.audience, "private");
        assert_eq!(v.snapshot, s);
        v.go_project("codegraph", c);
        v.workbench.set("cg-omit", "src/private.rs");
        apply_scope(v);
        assert!(!v.workbench.codegraph.current(&proof));
        assert!(v.workbench.evidence.is_empty());
        assert!(!v
            .workbench
            .codegraph
            .graph
            .nodes
            .iter()
            .any(|n| n.path == "src/private.rs"));
        c.notify();
    });
    for i in 1..5 {
        click(&mut cx, &format!("cg-mode-{i}"));
        let pane = ["", "cg-path", "cg-impact", "cg-diff", "cg-boundary"][i];
        assert!(cx.render_frame().unwrap().bounds(pane).is_some());
    }
    click(&mut cx, "cg-forget");
    assert!(v.read(&cx.app).workbench.codegraph.graph.nodes.is_empty());
}

#[test]
fn manual_events_stay_in_local_jobs_and_restore_without_cloud_state() {
    let mut cx = TestAppContext::new(1280., 2200.);
    let snapshot = hosted::workspace(None, "QA".into(), "2026-02-01".into());
    let v = View::spawn_initial(&mut cx.app, None, Some(snapshot.clone()));
    cx.mount_root_view(&v);
    v.update(&mut cx.app, |v, c| {
        v.go_project("codegraph", c);
        let batch = json!({"repo":"local-id","branch":"staging","commit":"abc1234","working":true,
            "files":[{"path":"src/sensitive.rs","body":"fn private_handler() {}"}]});
        finish(v, "folder", Ok(batch), c);
        v.workbench.set("cg-artifact", "Release 12");
        c.notify();
    });
    click(&mut cx, "cg-attach");
    click(&mut cx, "cg-events-save");
    let data = v.update(&mut cx.app, |v, c| {
        let job = v.workbench.take().unwrap();
        assert_eq!(job.op, "events-save");
        let text = job.data.as_str().unwrap();
        assert!(text.contains("Release 12"));
        assert!(!text.contains("sensitive") && !text.contains("private_handler"));
        v.finish_project(job.id, Ok(Value::Bool(true)), c);
        apply_scope(v);
        assert!(v.workbench.codegraph.graph.export_events().is_none());
        job.data
    });
    click(&mut cx, "cg-events-open");
    v.update(&mut cx.app, |v, c| {
        let job = v.workbench.take().unwrap();
        assert_eq!(job.op, "events-open");
        assert!(job.data.is_null());
        v.finish_project(job.id, Ok(data), c);
        let graph = &v.workbench.codegraph.graph;
        assert_eq!(graph.nodes.last().unwrap().label, "Release 12");
        assert!(graph.edges.last().unwrap().inferred);
        assert!(v.workbench.evidence.is_empty());
        assert_eq!(v.snapshot, snapshot);
    });
}

#[test]
fn local_coverage_is_cleared_on_scope_change_and_never_persisted() {
    let mut cx = TestAppContext::new(1280., 2000.);
    let snapshot = hosted::workspace(None, "QA".into(), "2026-02-01".into());
    let v = View::spawn_initial(&mut cx.app, None, Some(snapshot.clone()));
    cx.mount_root_view(&v);
    v.update(&mut cx.app, |v, c| {
        v.go_project("codegraph", c);
        let batch = json!({"repo":"local","branch":"trial","commit":"folder","working":true,
            "files":[{"path":"src/api.rs","body":"fn run() {}"}]});
        finish(v, "folder", Ok(batch), c);
        c.notify();
    });
    click(&mut cx, "cg-mode-2");
    click(&mut cx, "cg-lcov");
    v.update(&mut cx.app, |v, c| {
        let job = v.workbench.take().unwrap();
        assert_eq!(job.op, "lcov-open");
        assert!(job.data.is_null());
        v.finish_project(
            job.id,
            Ok(json!("SF:src/api.rs\nDA:1,5\nend_of_record\n")),
            c,
        );
        let s = &v.workbench.codegraph;
        assert_eq!(s.graph.coverage_hits(s.selected), Some(5));
        apply_scope(v);
        assert_eq!(v.workbench.codegraph.graph.coverage_verified(), None);
        assert_eq!(v.snapshot, snapshot);
    });
}
