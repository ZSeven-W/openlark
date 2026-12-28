//! These paths start with a real snapshot, unlike the stand-alone demo suites.
use jian_ui::{ElementId, Entity, TestAppContext};
use openlark_core::{hosted, project, NavModule, WorkspaceSnapshot};
use openlark_ui::{views::drive::StructuredPreview, OpenLarkAppView};

fn empty() -> WorkspaceSnapshot {
    hosted::workspace(None, "Test Person".into(), project::today())
}

fn mount(snapshot: WorkspaceSnapshot, width: f32) -> (TestAppContext, Entity<OpenLarkAppView>) {
    let mut cx = TestAppContext::new(width, 844.);
    let view = OpenLarkAppView::spawn_initial(&mut cx.app, None, Some(snapshot));
    cx.mount_root_view(&view);
    (cx, view)
}

fn switch(cx: &mut TestAppContext, view: &Entity<OpenLarkAppView>, module: NavModule) {
    view.update(&mut cx.app, |v, c| {
        v.switch_module(module);
        c.notify();
    });
    cx.render_frame().unwrap();
}

fn click(cx: &mut TestAppContext, id: impl Into<ElementId>) {
    let id = id.into();
    let r = cx
        .window
        .element_bounds(&id)
        .unwrap_or_else(|| panic!("missing {id:?}"));
    assert!(
        cx.click(r.origin.x + r.size.x / 2., r.origin.y + r.size.y / 2.),
        "{id:?}"
    );
    cx.render_frame().unwrap();
}

#[test]
fn empty_workspace_does_not_claim_activity() {
    let (mut cx, view) = mount(empty(), 1280.);
    let v = view.read(&cx.app);
    let a = &v.admin_extras;
    assert!(a.file_preview.files.is_empty() && a.upload_queue.items.is_empty());
    assert!(a.survey.responses.is_empty() && a.survey.share_url.is_empty());
    assert!(a.auth.pats.is_empty() && a.auth.sessions.is_empty() && a.auth.passkeys.is_empty());
    assert!(a.admin.audit_logs.is_empty() && a.admin.webhooks.is_empty());
    assert!(a.admin.iam.sync_log.is_empty() && a.admin.storage.quotas.is_empty());
    assert!(v.doc_extras.versions.is_empty() && v.doc_extras.suggestions.is_empty());
    assert!(v.sheet_extras.cell_history.is_empty() && v.sheet_extras.charts.is_empty());
    assert!(v.slides_extras.comments.is_empty() && v.slides_extras.animations.is_empty());
    assert!(v.base_extras.automations.is_empty() && v.base_extras.gantt_dependencies.is_empty());
    assert_eq!(v.wb_extras.current_voter, "Test Person");
    for module in [
        NavModule::Home,
        NavModule::Recent,
        NavModule::Favorites,
        NavModule::Wiki,
        NavModule::Ai,
        NavModule::Design,
        NavModule::Trash,
        NavModule::Drive,
    ] {
        switch(&mut cx, &view, module);
    }
    for tab in ["dr-scope-shared", "dr-scope-mine"] {
        click(&mut cx, tab);
        let frame = cx.render_frame().unwrap();
        assert!(frame.bounds("dr-rich-files-grid").is_none());
        assert!(frame.bounds("dr-file-table").is_none());
    }
    assert!(view.read(&cx.app).snapshot.docs.is_empty());
}

#[test]
fn new_content_is_blank_and_existing_data_survives_reopening() {
    let mut saved = empty();
    saved.workspaces[0].id = 42;
    let (mut cx, view) = mount(saved, 1200.);
    for kind in ["doc", "sheet", "slides", "base", "board", "folder"] {
        view.update(&mut cx.app, |v, c| {
            v.create_new_item("Real title", kind, c);
            c.notify()
        });
        cx.render_frame().unwrap();
    }
    let mut saved = view.read(&cx.app).snapshot.clone();
    assert_eq!(saved.docs.len(), 6);
    assert!(saved
        .docs
        .iter()
        .all(|doc| doc.workspace_id == 42 && doc.created_at == project::today()));
    assert!(saved.doc_contents[0].markdown.trim().is_empty());
    assert!(saved.sheets[0].sheets[0].cells.is_empty());
    assert!(saved.bases[0].records.is_empty());
    assert!(saved.slides[0].pages[0].bullets.is_empty());
    assert!(saved.boards[0].nodes.is_empty());
    saved.doc_contents[0].markdown = "An existing note".into();
    let (mut cx, view) = mount(saved.clone(), 1280.);
    switch(&mut cx, &view, NavModule::Drive);
    assert!(cx.render_frame().unwrap().bounds("dr-file-table").is_some());
    assert_eq!(view.read(&cx.app).snapshot, saved);
}

#[test]
fn directory_handles_invalid_email_and_real_department_and_deduplicates() {
    let (mut cx, view) = mount(empty(), 1280.);
    switch(&mut cx, &view, NavModule::Org);
    let frame = cx.render_frame().unwrap();
    assert!(frame.bounds("org-stat-members").is_none());
    assert!(frame.bounds("org-members-list").is_none());
    assert!(frame.bounds(("admin-tab", 1usize)).is_none());
    for (email, open_form) in [
        ("invalid", true),
        ("test@example.org", false),
        ("Test@example.org", true),
    ] {
        if open_form {
            click(&mut cx, "org-invite-open-btn");
        }
        view.update(&mut cx.app, |v, c| {
            c.update_entity(&v.org_email_input, |i, c| {
                i.set_value(email);
                c.notify()
            });
            c.update_entity(&v.org_department_input, |i, c| {
                i.set_value("Research");
                c.notify()
            });
            c.notify();
        });
        cx.render_frame().unwrap();
        click(&mut cx, "org-invite-submit");
        if email == "invalid" {
            assert!(view.read(&cx.app).snapshot.org_members.is_empty());
            assert!(cx
                .render_frame()
                .unwrap()
                .bounds("org-invite-dialog")
                .is_some());
        }
    }
    let v = view.read(&cx.app);
    assert_eq!(v.snapshot.org_members.len(), 1);
    assert_eq!(v.snapshot.org_members[0].department, "Research");
    assert_eq!(v.snapshot.collaborators.len(), 1);
    assert!(cx
        .render_frame()
        .unwrap()
        .bounds("org-members-list")
        .is_some());
    click(&mut cx, ("admin-tab", 3usize));
    assert!(cx
        .render_frame()
        .unwrap()
        .bounds("org-account-usage")
        .is_some());
}

#[test]
fn compact_directory_switches_sections_without_a_wall_of_tabs() {
    let (mut cx, view) = mount(empty(), 390.);
    switch(&mut cx, &view, NavModule::Org);
    assert!(cx
        .render_frame()
        .unwrap()
        .bounds("admin-tab-strip")
        .is_none());
    click(&mut cx, "org-section-toggle");
    click(&mut cx, ("admin-tab", 3usize));
    let frame = cx.render_frame().unwrap();
    assert!(frame.bounds("org-account-usage").is_some());
    assert!(frame.bounds("admin-tab-strip").is_none());
}

#[test]
fn previews_do_not_append_items_or_fall_back_to_example_data() {
    let mut preview = openlark_ui::views::drive::FilePreviewState::default();
    for _ in 0..2 {
        preview.open_workspace_doc(10, "Title", "doc", Some("My notes"));
        assert_eq!(
            preview.active_file().unwrap().text_source.as_deref(),
            Some("My notes")
        );
        preview.open_workspace_doc(20, "Numbers", "sheet", None);
        assert!(
            matches!(&preview.parsed_preview,Some(StructuredPreview::XlsxWorkbook{rows,total_cells:0,..}) if rows.is_empty())
        );
        preview.open_workspace_doc(30, "Talk", "slides", None);
        assert!(
            matches!(&preview.parsed_preview,Some(StructuredPreview::PptxDeck{slides}) if slides.is_empty())
        );
        assert!(preview.files.is_empty());
    }
}

#[test]
fn comments_calendar_and_subtasks_use_the_workspace_identity() {
    let (mut cx, view) = mount(empty(), 1200.);
    view.update(&mut cx.app, |v, c| {
        v.create_new_item("Meeting", "slides", c);
        v.add_slide_comment("A note", c).unwrap();
        assert_eq!(v.slides_extras.comments[0].author, v.snapshot.user.name);
        v.create_new_item("First", "base", c);
        let id = v.add_base_table(Some("More tasks"), c);
        assert!(v
            .snapshot
            .docs
            .iter()
            .any(|d| d.id == id && d.kind == "base"));
        let parent = v.base_add_record_on_date(&project::today(), c).unwrap();
        v.add_hierarchy_child(parent, Some("Child"), c).unwrap();
        let tbl = v.active_base_table().unwrap();
        assert_eq!(tbl.records.len(), 2);
        assert!(tbl.records.iter().all(|r| r.owner == "Test Person"));
    });
}

#[test]
fn drive_only_previews_the_selected_workspaces_own_rows() {
    let mut saved = openlark_core::seed::default_snapshot();
    saved
        .docs
        .retain(|d| d.kind == "sheet" || d.kind == "slides");
    let sheet = &mut saved.sheets[0].sheets[0];
    sheet.cells[0].computed = "Current value".into();
    saved.slides[0].pages[0].title = "Current slide".into();
    for kind in ["sheet", "slides"] {
        let mut data = saved.clone();
        for d in &mut data.docs {
            d.parent_id = None;
            d.workspace_id = if d.kind == kind {
                data.workspaces[0].id
            } else {
                87
            };
        }
        let (mut cx, v) = mount(data, 1200.);
        switch(&mut cx, &v, NavModule::Drive);
        assert!(cx
            .render_frame()
            .unwrap()
            .bounds(("dr-file-row", 1usize))
            .is_none());
        click(&mut cx, ("dr-prev", 0usize));
        let preview = &v.read(&cx.app).admin_extras.file_preview;
        assert!(preview.files.is_empty());
        match preview.parsed_preview.as_ref().unwrap() {
            StructuredPreview::XlsxWorkbook { rows, .. } => {
                assert!(rows.iter().flatten().any(|s| s == "Current value"))
            }
            StructuredPreview::PptxDeck { slides } => assert_eq!(slides[0].0, "Current slide"),
            _ => panic!("unexpected preview"),
        }
    }
}

#[test]
fn inserted_blocks_start_without_votes_or_broken_sample_urls() {
    use openlark_ui::block_editor::{BlockKind, PollData};
    assert_eq!(PollData::parse("").total_votes(), 0);
    for kind in [
        BlockKind::Image,
        BlockKind::Audio,
        BlockKind::Video,
        BlockKind::FileAttachment,
    ] {
        assert!(!kind.default_payload().contains("://"));
    }
}
