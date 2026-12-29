use super::*;
use jian_ui::TestAppContext;
use openlark_core::{hosted, project};

fn mounted(width: f32) -> (TestAppContext, Entity<View>) {
    let mut cx = TestAppContext::new(width, 1750.);
    let mut s = hosted::workspace(None, "Researcher".into(), "2026-01-01".into());
    project::add_note(&mut s, None, "First", "Budget: 500");
    project::add_note(&mut s, None, "Second", "Budget: 720");
    let v = View::spawn_initial(&mut cx.app, None, Some(s));
    cx.mount_root_view(&v);
    v.update(&mut cx.app, |v, c| {
        v.go_project("studio", c);
        v.workbench.set(QUERY, "Budget");
    });
    (cx, v)
}
fn click(cx: &mut TestAppContext, name: &'static str) {
    let r = cx
        .render_frame()
        .unwrap()
        .bounds(name)
        .unwrap_or_else(|| panic!("Missing {name}"));
    let pos = r.origin + r.size * 0.5;
    assert!(cx.click(pos.x, pos.y), "{name}");
    cx.render_frame().unwrap();
}
#[test]
fn three_panes_support_source_selection_manual_edit_review_and_native_save() {
    let (mut cx, v) = mounted(1470.);
    let screen = cx.render_frame().unwrap();
    let src = screen.bounds("studio-sources").unwrap();
    let chat = screen.bounds("studio-chat").unwrap();
    let out = screen.bounds("studio-results").unwrap();
    assert!(
        src.origin.x + src.size.x <= chat.origin.x && chat.origin.x + chat.size.x <= out.origin.x
    );
    click(&mut cx, "studio-ask");
    assert_eq!(v.read(&cx.app).workbench.evidence.len(), 2);
    click(&mut cx, "studio-toggle-1");
    click(&mut cx, "studio-make");
    assert_eq!(
        v.read(&cx.app)
            .workbench
            .studio
            .draft
            .as_ref()
            .unwrap()
            .parts
            .len(),
        1
    );
    click(&mut cx, "studio-edit-0");
    v.update(&mut cx.app, |v, c| {
        v.workbench.set(EDIT, "Reviewed by the team");
        c.notify()
    });
    click(&mut cx, "studio-edit-apply");
    click(&mut cx, "studio-review");
    assert!(approved(v.read(&cx.app)).is_some());
    click(&mut cx, "studio-save-doc");
    let v = v.read(&cx.app);
    assert!(v
        .snapshot
        .doc_contents
        .last()
        .unwrap()
        .markdown
        .contains("Reviewed by the team"));
    assert_eq!(studio::history(&v.snapshot, 1).len(), 1);
}

#[test]
fn exports_recheck_access_and_selection_before_the_host_request() {
    let (mut cx, v) = mounted(1280.);
    v.update(&mut cx.app, |v, c| {
        ask(v, false);
        make(v);
        approve(v);
        assert!(approved(v).is_some());
        v.snapshot.docs[0].trashed = true;
        export(v, FileFormat::Markdown);
        assert!(!v.workbench.busy);
        assert!(v.workbench.take().is_none());
        assert!(v.workbench.studio.approved.is_none());
        assert!(!v.workbench.status.is_empty());
        v.workbench.notebook = "different".into();
        assert!(preview(v).is_err());
        c.notify();
    });
}
#[test]
fn code_path_replaces_an_open_preview_and_requires_new_approval() {
    let (mut cx, v) = mounted(1470.);
    click(&mut cx, "studio-ask");
    click(&mut cx, "studio-make");
    click(&mut cx, "studio-review");
    assert!(approved(v.read(&cx.app)).is_some());
    v.update(&mut cx.app, |v, c| v.go_project("codegraph", c));
    click(&mut cx, "cg-folder");
    v.update(&mut cx.app, |v, c| {
        let job = v.workbench.take().unwrap();
        let batch = json!({
            "repo":"sample", "branch":"main", "commit":"abc1234", "working":true,
            "files":[{"path":"src/lib.rs","body":"pub fn check() {}\npub fn send() { check(); }"}]
        });
        v.finish_project(job.id, Ok(batch), c);
    });
    let graph = cx.render_frame().unwrap();
    let bounds = (0..8)
        .find_map(|i| graph.bounds(format!("cg-follow-{i}")))
        .expect("select a path in the imported graph");
    let point = bounds.origin + bounds.size * 0.5;
    assert!(cx.click(point.x, point.y));
    click(&mut cx, "cg-study");
    let panel = cx.render_frame().unwrap();
    assert!(panel.bounds("studio-sources").is_some());
    assert!(panel.bounds("studio-review-panel").is_none());
    let view = v.read(&cx.app);
    assert!(view.workbench.studio.approved.is_none());
    assert!(view.workbench.studio.draft.is_none());
    assert!(!selected(view).is_empty());
    assert!(selected(view)
        .iter()
        .all(|e| view.workbench.codegraph.current(e)));
    click(&mut cx, "studio-make");
    click(&mut cx, "studio-review");
    assert!(approved(v.read(&cx.app)).is_some());
}

#[test]
fn switching_sources_keeps_manual_work_but_cannot_export_the_previous_draft() {
    let (mut cx, v) = mounted(1470.);
    v.update(&mut cx.app, |v, c| {
        ask(v, false);
        let other = v.workbench.evidence.pop().unwrap();
        make(v);
        start_edit(v, 0);
        v.workbench.set(EDIT, "Keep my draft");
        apply(v, 0);
        approve(v);
        assert!(approved(v).is_some());
        v.go_project("notebooks", c);
        v.workbench.evidence = vec![other];
        v.go_project("studio", c);
        assert!(v.workbench.studio.approved.is_none());
        assert!(preview(v).is_err());
        assert_eq!(
            v.workbench.studio.draft.as_ref().unwrap().parts[0].text(),
            "Keep my draft"
        );
    });
    let panel = cx.render_frame().unwrap();
    assert!(panel.bounds("studio-review").is_none());
    click(&mut cx, "studio-make");
    assert!(v.read(&cx.app).workbench.studio.pending_discard);
}

#[test]
fn phone_stacks_source_chat_and_output_without_horizontal_overlap() {
    let (mut cx, _) = mounted(390.);
    let screen = cx.render_frame().unwrap();
    let src = screen.bounds("studio-sources").unwrap();
    let chat = screen.bounds("studio-chat").unwrap();
    let out = screen.bounds("studio-results").unwrap();
    assert!(
        src.origin.y + src.size.y <= chat.origin.y && chat.origin.y + chat.size.y <= out.origin.y
    );
    for panel in [src, chat, out] {
        assert!(panel.origin.x >= 0. && panel.origin.x + panel.size.x <= 390.5);
    }
}

#[test]
fn native_copies_open_in_their_editors_and_can_be_changed_without_mutating_sources() {
    let (mut cx, v) = mounted(1470.);
    for target in [
        Target::Document,
        Target::Sheet,
        Target::Board,
        Target::Slides,
    ] {
        v.update(&mut cx.app, |v, c| {
            v.go_project("studio", c);
            v.workbench.set(QUERY, "Budget");
            ask(v, false);
            // Only use the original two documents, never an earlier output.
            v.workbench
                .evidence
                .retain(|e| matches!(e.title.as_str(), "First" | "Second"));
            make(v);
            approve(v);
            commit(v, c, target);
            let receipt = studio::history(&v.snapshot, 1).pop().unwrap();
            assert!(!v.workbench.open);
            assert_eq!(receipt.target, target);
            assert_eq!(receipt.sources.len(), 2);
            let id = receipt.doc_id;
            match target {
                Target::Document => {
                    assert_eq!(v.active_doc_id, id);
                    v.update_active_doc_title("Edited report", c);
                    assert!(v
                        .snapshot
                        .docs
                        .iter()
                        .any(|d| d.id == id && d.title == "Edited report"));
                }
                Target::Sheet => {
                    assert_eq!(v.active_sheet_doc_id, id);
                    v.selected_cell = (1, 1);
                    v.apply_sheet_formula("Edited detail", c);
                    assert_eq!(v.current_sheet_cell_raw(0, 1, 1), "Edited detail");
                }
                Target::Board => {
                    assert_eq!(v.active_board_doc_id, id);
                    let count = v.snapshot.boards.last().unwrap().nodes.len();
                    v.add_board_node(c);
                    assert_eq!(v.snapshot.boards.last().unwrap().nodes.len(), count + 1);
                }
                Target::Slides => {
                    assert_eq!(v.active_slides_doc_id, id);
                    let count = v.snapshot.slides.last().unwrap().pages.len();
                    v.add_slide_page(c);
                    assert_eq!(v.snapshot.slides.last().unwrap().pages.len(), count + 1);
                }
                _ => unreachable!(),
            }
            for original in &v.workbench.evidence {
                assert!(valid(v, original));
            }
        });
    }
}

#[test]
fn approved_manual_narration_keeps_original_evidence_and_needs_script_confirmation() {
    let (mut cx, v) = mounted(1470.);
    v.update(&mut cx.app, |v, c| {
        ask(v, false);
        make(v);
        let original = v.workbench.studio.draft.as_ref().unwrap().parts[0]
            .source
            .clone();
        start_edit(v, 0);
        v.workbench.set(EDIT, "A reviewed funding commitment");
        apply(v, 0);
        approve(v);
        handoff(v, c);
        assert_eq!(v.workbench.section, "media");
        assert_eq!(
            v.workbench.value("lesson-text"),
            "A reviewed funding commitment"
        );
        assert_eq!(v.workbench.evidence[0], original);
        assert!(v.workbench.take().is_none());
    });
    let panel = cx.render_frame().unwrap();
    assert!(panel.bounds("lesson-approve").is_some());
    assert!(panel.bounds("lesson-play").is_none());
    click(&mut cx, "lesson-approve");
    click(&mut cx, "lesson-export");
    click(&mut cx, "lesson-srt");
    v.update(&mut cx.app, |v, _| {
        let job = v.workbench.take().unwrap();
        assert_eq!(job.op, "srt");
        let bytes = STANDARD.decode(job.data["data"].as_str().unwrap()).unwrap();
        assert!(String::from_utf8(bytes)
            .unwrap()
            .contains("A reviewed funding commitment"));
    });
}

#[test]
fn long_edits_and_revoked_evidence_cannot_fall_back_to_unreviewed_narration() {
    let (mut cx, v) = mounted(1470.);
    v.update(&mut cx.app, |v, c| {
        ask(v, false);
        make(v);
        start_edit(v, 0);
        v.workbench.set(EDIT, "A".repeat(481));
        apply(v, 0);
        approve(v);
        let before = v.workbench.evidence.clone();
        handoff(v, c);
        assert_eq!(v.workbench.section, "studio");
        assert_eq!(v.workbench.evidence, before);
        assert!(v.workbench.status.contains("480"));
        start_edit(v, 0);
        v.workbench.set(EDIT, "Reviewed text");
        apply(v, 0);
        approve(v);
        v.snapshot.docs[0].trashed = true;
        handoff(v, c);
        assert_eq!(v.workbench.section, "studio");
        assert!(v.workbench.studio.approved.is_none());
        assert!(v.workbench.take().is_none());
    });
}
