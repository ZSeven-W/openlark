use super::*;
use jian_ui::TestAppContext;
use openlark_core::{hosted, project};

fn click(cx: &mut TestAppContext, id: &str) {
    let bounds = cx
        .render_frame()
        .unwrap()
        .bounds(id.to_owned())
        .unwrap_or_else(|| panic!("missing {id}"));
    assert!(
        cx.click(
            bounds.origin.x + bounds.size.x * 0.5,
            bounds.origin.y + bounds.size.y * 0.5
        ),
        "click {id}"
    );
    cx.render_frame().unwrap();
}

#[test]
fn choose_ask_save_and_switch_clears_the_query_and_evidence() {
    let mut s = hosted::workspace(None, "Kai".to_owned(), "2026-01-01".to_owned());
    let id = project::add_note(&mut s, None, "Milestone", "Release: 15 May");
    let mut cx = TestAppContext::new(1380., 956.);
    let v = View::spawn_initial(&mut cx.app, None, Some(s));
    cx.mount_root_view(&v);
    v.update(&mut cx.app, |v, c| v.go_project("notebooks", c));
    click(&mut cx, "nb-new");
    v.update(&mut cx.app, |v, c| {
        v.workbench.set("nb-title", "Selected sources");
        c.notify();
    });
    click(&mut cx, "nb-create");
    click(&mut cx, &format!("nb-doc-{id}"));
    click(&mut cx, "nb-picker-close");
    click(&mut cx, "nb-research");
    v.update(&mut cx.app, |v, c| {
        v.workbench.set("hub-query", "release");
        c.notify();
    });
    click(&mut cx, "nb-ask");
    assert_eq!(v.read(&cx.app).workbench.evidence.len(), 1);
    assert!(cx.render_frame().unwrap().bounds("nb-hit-0").is_some());
    click(&mut cx, "nb-save");
    assert_eq!(v.read(&cx.app).snapshot.doc_contents.len(), 2);
    click(&mut cx, "nb-workspace");
    assert!(v.read(&cx.app).workbench.evidence.is_empty());
    assert!(v.read(&cx.app).workbench.value("hub-query").is_empty());
}

#[test]
fn source_preview_does_not_commit_until_confirmed_or_move_to_another_book() {
    let mut s = hosted::workspace(None, "Kai".to_owned(), "2026-01-01".to_owned());
    let mut lib = Library::default();
    let id = lib.create("Notes", "private").unwrap();
    lib.write(&mut s, 1).unwrap();
    let file = SourceFile {
        path: "evidence.srt".into(),
        data: b"1\n00:00:02,000 --> 00:00:03,500\nOriginal subtitles".to_vec(),
    };
    let payload = json!({"files":[file]});
    let mut cx = TestAppContext::new(1280., 920.);
    let v = View::spawn_initial(&mut cx.app, None, Some(s));
    cx.mount_root_view(&v);
    v.update(&mut cx.app, |v, c| {
        v.go_project("notebooks", c);
        select(v, &id);
        change_tab(v, Tab::Sources);
        v.workbench.notebooks.pending = Some((1, id.clone(), String::new(), String::new()));
        finish(v, "files", Ok(payload.clone()), c);
        assert!(Library::read(&v.snapshot, 1)
            .get(&id)
            .unwrap()
            .sources
            .is_empty());
        select(v, "");
        finish(v, "files", Ok(payload.clone()), c);
        assert!(v.workbench.notebooks.preview.is_empty());
        select(v, &id);
        change_tab(v, Tab::Sources);
        v.workbench.notebooks.pending = Some((1, id.clone(), String::new(), String::new()));
        finish(v, "files", Ok(payload), c);
        library::save_batch(v);
        assert!(poll(v, c));
        let ev = nb::recall(&v.snapshot, 1, &id, "subtitles", 1)
            .pop()
            .unwrap();
        jump(v, &ev, c);
    });
    assert!(cx.render_frame().unwrap().bounds("nb-read-reset").is_some());
}

#[test]
fn compare_on_desktop_and_narrow_views_and_expand_authorized_sources() {
    for width in [1440., 700.] {
        let mut s = hosted::workspace(None, "Kai".into(), "2026-01-01".into());
        project::add_note(&mut s, None, "First", "Duration: 3 days");
        project::add_note(&mut s, None, "Second", "Duration: 2 days");
        let mut cx = TestAppContext::new(width, 900.);
        let v = View::spawn_initial(&mut cx.app, None, Some(s));
        cx.mount_root_view(&v);
        v.update(&mut cx.app, |v, c| {
            v.go_project("notebooks", c);
            v.workbench.set("hub-query", "Duration");
            c.notify();
        });
        click(&mut cx, "nb-ask");
        let frame = cx.render_frame().unwrap();
        let first = frame.bounds("nb-conflict-0-1-0").unwrap();
        let second = frame.bounds("nb-conflict-0-1-1").unwrap();
        if width > 1000. {
            assert!(first.origin.x + first.size.x <= second.origin.x);
        } else {
            assert!(first.origin.y + first.size.y <= second.origin.y);
        }
        click(&mut cx, "nb-show-citations");
        assert!(v.read(&cx.app).workbench.notebooks.show_citations);
        click(&mut cx, "nb-adjust");
        assert!(v.read(&cx.app).workbench.notebooks.selecting);
    }
}
