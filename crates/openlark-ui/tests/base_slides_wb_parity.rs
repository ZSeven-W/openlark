use std::collections::HashSet;

use jian_ui::{Color, ElementId, TestAppContext, WgpuWindowHost};
use openlark_core::base_engine::FieldType;
use openlark_core::model::{BaseStatus, NavModule};
use openlark_ui::app_view::BaseViewMode;
use openlark_ui::views::base_views::{
    compute_multilevel_groups, evaluate_formula_preview, field_type_label, flatten_hierarchy_rows,
    BaseGroupField, BaseViewRole, FormBranchOp,
};
use openlark_ui::views::slides_extras::{
    AnimationCategory, AnimationTrigger, FooterLayoutPreset, PresenterTool, SlideChartKind,
    SlidesSidePanel,
};
use openlark_ui::views::wb_extras::{
    build_mindmap_outline_rows, compute_minimap_bounds, SwimlaneOrientation,
};
use openlark_ui::OpenLarkAppView;

#[test]
fn base_all_8_views_multitable_fields_grouping_automation_and_rbac() {
    let mut cx = TestAppContext::new(1360.0, 860.0);
    let view = OpenLarkAppView::spawn(&mut cx.app, None);
    cx.mount_root_view(&view);

    view.update(&mut cx.app, |v, vcx| {
        v.switch_module(NavModule::Base);
        vcx.notify();
    });

    // 1. Render all 8 BaseViewMode views cleanly
    let all_modes = [
        (BaseViewMode::Grid, "base-grid-scroll"),
        (BaseViewMode::Kanban, "base-kanban-scroll"),
        (BaseViewMode::Dashboard, "base-dashboard-scroll"),
        (BaseViewMode::Gallery, "base-gallery-view"),
        (BaseViewMode::Calendar, "base-calendar-view"),
        (BaseViewMode::Gantt, "base-gantt-view"),
        (BaseViewMode::Hierarchy, "base-hierarchy-view"),
        (BaseViewMode::Form, "base-form-view"),
    ];
    for (mode, expected_id) in all_modes {
        view.update(&mut cx.app, |v, vcx| {
            v.base_mode = mode;
            v.main_scroll_y = 0.0;
            vcx.notify();
        });
        let snap = cx.render_frame().expect("render base mode");
        assert!(
            snap.bounds("base-table-tabs-bar").is_some(),
            "multi-table tabs bar should render in {mode:?}"
        );
        assert!(
            snap.bounds(expected_id).is_some(),
            "expected element `{expected_id}` in {mode:?}"
        );
    }

    // 2. Gallery: inspect record banner
    view.update(&mut cx.app, |v, vcx| {
        v.base_mode = BaseViewMode::Gallery;
        v.base_extras.inspected_record_id = Some(1);
        vcx.notify();
    });
    let snap_gal = cx.render_frame().expect("gallery inspect");
    assert!(snap_gal.bounds("base-record-inspect-banner").is_some());

    // 3. Calendar: prev/next month navigation + add record on date
    let before_count = view.read(&cx.app).active_base_table().unwrap().records.len();
    view.update(&mut cx.app, |v, vcx| {
        v.base_mode = BaseViewMode::Calendar;
        let orig_m = v.base_extras.calendar_month;
        v.base_calendar_step_month(1);
        assert_ne!(v.base_extras.calendar_month, orig_m);
        v.base_calendar_step_month(-1);
        assert_eq!(v.base_extras.calendar_month, orig_m);
        let rid = v
            .base_add_record_on_date("2026-06-18", vcx)
            .expect("record added on date");
        let rec = v
            .active_base_table()
            .unwrap()
            .records
            .iter()
            .find(|r| r.id == rid)
            .unwrap();
        assert_eq!(rec.due_date, "2026-06-18");
        vcx.notify();
    });
    assert_eq!(
        view.read(&cx.app).active_base_table().unwrap().records.len(),
        before_count + 1
    );

    // 4. Gantt: shift, resize duration, add dependency, verify dependency canvas renders
    view.update(&mut cx.app, |v, vcx| {
        v.base_mode = BaseViewMode::Gantt;
        v.gantt_shift_record(1, 2);
        assert_eq!(v.base_extras.gantt_start_offsets.get(&1), Some(&2));
        let orig_dur = v.active_base_table().unwrap().records[0].estimate_days;
        v.gantt_resize_record(1, 2);
        assert_eq!(
            v.active_base_table().unwrap().records[0].estimate_days,
            (orig_dur + 2).min(21)
        );
        assert!(v.gantt_add_dependency(1, 4));
        assert!(v.base_extras.gantt_dependencies.contains(&(1, 4)));
        vcx.notify();
    });
    let snap_gantt = cx.render_frame().expect("gantt render");
    assert!(snap_gantt.bounds("base-gantt-dep-canvas").is_some());

    // 5. Hierarchy: collapse/expand + add child creates real BaseRecord linked to parent
    let count_pre_child = view.read(&cx.app).active_base_table().unwrap().records.len();
    view.update(&mut cx.app, |v, vcx| {
        v.base_mode = BaseViewMode::Hierarchy;
        let child_id = v
            .add_hierarchy_child(1, Some("子模块接口联调"), vcx)
            .expect("child created");
        assert_eq!(v.base_extras.hierarchy_parents.get(&child_id), Some(&1));

        let recs = v.active_base_table().unwrap().records.clone();
        let refs: Vec<_> = recs.iter().collect();
        let expanded_rows = flatten_hierarchy_rows(
            &refs,
            &v.base_extras.hierarchy_parents,
            &v.base_extras.hierarchy_collapsed,
        );
        assert!(expanded_rows.iter().any(|(r, depth, _)| r.id == child_id && *depth == 1));

        v.toggle_hierarchy_collapse(1);
        let collapsed_rows = flatten_hierarchy_rows(
            &refs,
            &v.base_extras.hierarchy_parents,
            &v.base_extras.hierarchy_collapsed,
        );
        assert!(!collapsed_rows.iter().any(|(r, _, _)| r.id == child_id));
        v.toggle_hierarchy_collapse(1);
        vcx.notify();
    });
    assert_eq!(
        view.read(&cx.app).active_base_table().unwrap().records.len(),
        count_pre_child + 1
    );

    // 6. Form: conditional field visibility branching + public fill submit creating real record
    view.update(&mut cx.app, |v, vcx| {
        v.base_mode = BaseViewMode::Form;
        v.base_extras.form.public_fill_mode = true;
        v.base_extras.form.draft_priority = "P1".to_string();
        assert!(!v.base_extras.form.is_field_visible("escalation_reason"));
        vcx.notify();
    });
    let snap_form_p1 = cx.render_frame().expect("form p1");
    assert!(snap_form_p1
        .bounds("base-form-conditional-escalation")
        .is_none());

    view.update(&mut cx.app, |v, vcx| {
        v.base_extras.form.draft_priority = "P0".to_string();
        v.base_extras.form.draft_title = "核心发布阻断项".to_string();
        assert!(v.base_extras.form.is_field_visible("escalation_reason"));
        vcx.notify();
    });
    let snap_form_p0 = cx.render_frame().expect("form p0");
    assert!(snap_form_p0
        .bounds("base-form-conditional-escalation")
        .is_some());

    let pre_submit = view.read(&cx.app).active_base_table().unwrap().records.len();
    view.update(&mut cx.app, |v, vcx| {
        let new_id = v.submit_base_form(vcx).expect("form submit creates record");
        let rec = v
            .active_base_table()
            .unwrap()
            .records
            .iter()
            .find(|r| r.id == new_id)
            .unwrap();
        assert!(rec.title.contains("核心发布阻断项"));
        assert!(rec.title.contains("加急"));
        assert_eq!(v.base_extras.form.submissions_count, 1);
        // Verify rule op cycling works too
        assert_eq!(FormBranchOp::Equals.cycle(), FormBranchOp::NotEquals);
        vcx.notify();
    });
    assert_eq!(
        view.read(&cx.app).active_base_table().unwrap().records.len(),
        pre_submit + 1
    );

    // 7. Multi-table switching & creating a new table
    let orig_table_id = view.read(&cx.app).active_base_doc_id;
    let orig_tables_len = view.read(&cx.app).snapshot.bases.len();
    view.update(&mut cx.app, |v, vcx| {
        let new_tid = v.add_base_table(Some("客户工单表"), vcx);
        assert_eq!(v.active_base_doc_id, new_tid);
        assert_eq!(v.snapshot.bases.len(), orig_tables_len + 1);
        v.switch_base_table(orig_table_id);
        assert_eq!(v.active_base_doc_id, orig_table_id);
        vcx.notify();
    });

    // 8. Field Config Modal: all 23 FieldType::ALL + Formula eval + Link/Lookup/Rollup
    assert_eq!(FieldType::ALL.len(), 23);
    for ft in FieldType::ALL {
        assert!(!field_type_label(ft).is_empty());
    }
    let formula_res = evaluate_formula_preview(
        "IF([Estimate] > 2, [Progress] + 10, [Progress])",
        view.read(&cx.app).active_base_table().unwrap().records.first(),
    );
    assert!(formula_res.is_ok(), "formula eval failed: {formula_res:?}");

    view.update(&mut cx.app, |v, vcx| {
        v.base_extras.field_config_open = true;
        v.base_extras.draft_field_type = FieldType::Formula;
        let f1 = v.add_configured_base_field(vcx);
        v.base_extras.draft_field_type = FieldType::Lookup;
        let f2 = v.add_configured_base_field(vcx);
        assert_ne!(f1, f2);
        vcx.notify();
    });
    let snap_fc = cx.render_frame().expect("field config modal");
    assert!(snap_fc.bounds("base-field-config-modal").is_some());

    // 9. Multi-level grouping backed by `base_engine::query_records`
    view.update(&mut cx.app, |v, vcx| {
        v.base_extras.field_config_open = false;
        v.base_mode = BaseViewMode::Grid;
        v.base_extras.group_primary = Some(BaseGroupField::Status);
        v.base_extras.group_secondary = Some(BaseGroupField::Priority);
        let tbl = v.active_base_table().unwrap();
        let all_ids: HashSet<u64> = tbl.records.iter().map(|r| r.id).collect();
        let groups = compute_multilevel_groups(tbl, &all_ids, &v.base_extras);
        assert!(!groups.is_empty(), "primary groups should exist");
        assert!(
            groups.iter().any(|g| !g.sub_groups.is_empty()),
            "secondary sub-groups should be populated by base_engine::query_records"
        );
        vcx.notify();
    });
    let snap_grp = cx.render_frame().expect("grouped grid");
    assert!(snap_grp.bounds("base-grouped-grid").is_some());

    // 10. Automation rules panel & test-run execution
    view.update(&mut cx.app, |v, vcx| {
        v.base_extras.automation_panel_open = true;
        let new_rule_id = v.add_base_automation_rule(vcx);
        assert!(v.base_extras.automations.iter().any(|r| r.id == new_rule_id));
        // Mark first record Done with progress < 100 and test-run rule #1
        if let Some(tbl) = v.active_base_table_mut() {
            tbl.records[0].status = BaseStatus::Done;
            tbl.records[0].progress = 40;
            tbl.records[0].done = false;
        }
        let matched = v.test_run_base_automation(1, vcx);
        assert!(matched >= 1);
        assert_eq!(v.active_base_table().unwrap().records[0].progress, 100);
        assert!(v.active_base_table().unwrap().records[0].done);
        assert!(!v.base_extras.automation_logs.is_empty());
        vcx.notify();
    });
    let snap_auto = cx.render_frame().expect("automation panel");
    assert!(snap_auto.bounds("base-automation-panel").is_some());

    // 11. View-level RBAC permissions panel
    view.update(&mut cx.app, |v, vcx| {
        v.base_extras.automation_panel_open = false;
        v.base_extras.rbac_panel_open = true;
        v.set_view_rbac_role(BaseViewMode::Grid, BaseViewRole::Viewer);
        assert!(!v.active_view_rbac().can_edit_field("title"));
        v.set_view_rbac_role(BaseViewMode::Grid, BaseViewRole::Editor);
        assert!(v.active_view_rbac().can_edit_field("title"));
        v.toggle_view_rbac_field_locked(BaseViewMode::Grid, "title");
        assert!(!v.active_view_rbac().can_edit_field("title"));
        v.toggle_view_rbac_field_hidden(BaseViewMode::Grid, "due_date");
        assert!(!v.active_view_rbac().is_field_visible("due_date"));
        vcx.notify();
    });
    let snap_rbac = cx.render_frame().expect("rbac panel");
    assert!(snap_rbac.bounds("base-rbac-panel").is_some());
}

#[test]
fn slides_brand_kit_table_chart_animation_laser_ink_pptx_comments_versions() {
    let mut cx = TestAppContext::new(1360.0, 860.0);
    let view = OpenLarkAppView::spawn(&mut cx.app, None);
    cx.mount_root_view(&view);

    view.update(&mut cx.app, |v, vcx| {
        v.switch_module(NavModule::Slides);
        vcx.notify();
    });
    let snap0 = cx.render_frame().expect("slides initial");
    assert!(snap0.bounds("slides-extras-bar").is_some());

    // 1. Master Brand Kit Editor applied live across all slides
    view.update(&mut cx.app, |v, vcx| {
        v.slides_extras.active_panel = SlidesSidePanel::BrandKit;
        v.slides_extras.brand_kit.heading_scale = 1.2;
        v.slides_extras.brand_kit.footer_layout = FooterLayoutPreset::CenterBrand;
        v.select_brand_kit_preset(2, vcx); // 极光创投紫 #7C3AED
        let deck = v.active_slide_deck().unwrap();
        assert!(deck.pages.iter().all(|p| p.accent_hex == "#7C3AED"));
        vcx.notify();
    });
    let snap_bk = cx.render_frame().expect("brand kit drawer");
    assert!(snap_bk.bounds("slides-brand-kit-editor").is_some());

    // 2. Embedded Table & Chart Editor (Bar / Line / Pie)
    let mut chart_eid = 0u64;
    view.update(&mut cx.app, |v, vcx| {
        v.slides_extras.active_panel = SlidesSidePanel::DataEditor;
        v.add_slide_element("table", None, vcx);
        let tbl_id = v.selected_slide_elem_id.expect("table element selected");
        let orig_rows = v.active_slide_deck().unwrap().pages[v.active_slide_idx]
            .elements
            .iter()
            .find(|e| e.id == tbl_id)
            .unwrap()
            .rows
            .len();
        assert!(v.slide_table_add_row(tbl_id));
        assert!(v.slide_table_add_col(tbl_id));
        assert!(v.slide_table_set_cell(tbl_id, 1, 1, "99.5%"));
        let tbl_after = v.active_slide_deck().unwrap().pages[v.active_slide_idx]
            .elements
            .iter()
            .find(|e| e.id == tbl_id)
            .unwrap();
        assert_eq!(tbl_after.rows.len(), orig_rows + 1);
        assert_eq!(tbl_after.rows[1][1], "99.5%");

        v.add_slide_element("chart", None, vcx);
        chart_eid = v.selected_slide_elem_id.expect("chart element selected");
        assert!(v.slide_chart_add_point(chart_eid, "Q5", 120));
        assert!(v.slide_chart_adjust_point(chart_eid, 0, 15));
        v.slide_chart_set_kind(chart_eid, SlideChartKind::Line);
        vcx.notify();
    });
    let snap_line = cx.render_frame().expect("slides line chart");
    assert!(snap_line.bounds("slides-data-editor-panel").is_some());

    view.update(&mut cx.app, |v, vcx| {
        v.slide_chart_set_kind(chart_eid, SlideChartKind::Pie);
        vcx.notify();
    });
    let _ = cx.render_frame().expect("slides pie chart");

    // 3. Step-by-step Animation Orchestrator + Presenter Playback Step Preview
    view.update(&mut cx.app, |v, vcx| {
        v.slides_extras.active_panel = SlidesSidePanel::Animations;
        v.selected_slide_elem_id = Some(chart_eid);
        let a1 = v
            .add_slide_animation(AnimationCategory::Entrance, AnimationTrigger::OnClick)
            .expect("entrance anim");
        let a2 = v
            .add_slide_animation(AnimationCategory::Emphasis, AnimationTrigger::AfterPrevious)
            .expect("emphasis anim");
        let a3 = v
            .add_slide_animation(AnimationCategory::Exit, AnimationTrigger::OnClick)
            .expect("exit anim");
        v.reorder_slide_animation(a2, false);
        v.reorder_slide_animation(a2, true);
        assert!(a1 < a2 && a2 < a3);
        vcx.notify();
    });
    let snap_anim = cx.render_frame().expect("animation timeline");
    assert!(snap_anim.bounds("slides-animation-timeline").is_some());

    // Enter Presenter Mode and test Animation Step + Laser + Live Ink Sync
    view.update(&mut cx.app, |v, vcx| {
        let pid = v.active_slide_deck().unwrap().pages[v.active_slide_idx].id;
        v.presenter_mode = true;
        v.slides_extras.presenter_anim_step = 0;
        let (vis0, _) = v.slides_extras.element_presenter_state(pid, chart_eid);
        assert!(!vis0, "element with Entrance anim should be hidden at step 0");

        v.presenter_step_forward(vcx); // step 1: seeded bullet anim
        v.presenter_step_forward(vcx); // step 2: chart entrance + emphasis
        let (vis2, emp2) = v.slides_extras.element_presenter_state(pid, chart_eid);
        assert!(vis2, "element should appear at its Entrance step");
        assert!(emp2, "element with AfterPrevious Emphasis should highlight");

        v.presenter_step_forward(vcx); // step 3: chart exit
        let (vis3, _) = v.slides_extras.element_presenter_state(pid, chart_eid);
        assert!(!vis3, "element should hide after Exit step");

        // Laser & Live Ink Annotation Sync
        v.slides_extras.presenter_tool = PresenterTool::Laser;
        v.record_presenter_laser_point(0.25, 0.35);
        v.record_presenter_laser_point(0.45, 0.55);
        v.slides_extras.presenter_tool = PresenterTool::Pen;
        v.begin_presenter_ink_stroke(0.1, 0.2);
        v.extend_presenter_ink_stroke(0.6, 0.7);
        v.finish_presenter_ink_stroke();
        assert_eq!(v.slides_extras.ink_strokes.len(), 1);
        assert!(v.slides_extras.sync_broadcast_count >= 3);

        let payload = v.slides_extras.build_presenter_sync_payload(pid, v.active_slide_idx);
        v.clear_presenter_annotations();
        assert!(v.slides_extras.ink_strokes.is_empty());
        assert!(v.slides_extras.apply_remote_presenter_sync(&payload));
        assert_eq!(v.slides_extras.ink_strokes.len(), 1);
        vcx.notify();
    });
    let snap_pres = cx.render_frame().expect("presenter mode laser+ink");
    assert!(snap_pres
        .bounds("slides-presenter-annotation-canvas")
        .is_some());
    assert!(snap_pres.bounds("slide-pres-tool-laser").is_some());
    assert!(snap_pres.bounds("slide-pres-tool-pen").is_some());

    // 4. PPTX Export & Import round-trip via `openlark-ooxml::pptx`
    view.update(&mut cx.app, |v, vcx| {
        v.presenter_mode = false;
        let orig_pages = v.active_slide_deck().unwrap().pages.len();
        let pptx_bytes = v
            .export_active_deck_to_pptx(vcx)
            .expect("export PPTX succeeded");
        assert!(pptx_bytes.len() > 200);
        assert_eq!(&pptx_bytes[0..2], b"PK", "PPTX must be valid ZIP");
        let imported = v
            .import_pptx_bytes(&pptx_bytes, vcx)
            .expect("import PPTX succeeded");
        assert_eq!(imported, orig_pages);
        assert_eq!(v.active_slide_deck().unwrap().pages.len(), orig_pages * 2);
        vcx.notify();
    });

    // 5. Comments & Version History Snapshot + Restore
    view.update(&mut cx.app, |v, vcx| {
        v.slides_extras.active_panel = SlidesSidePanel::CommentsVersions;
        let cid = v
            .add_slide_comment("核对终版数据口径", vcx)
            .expect("comment added");
        v.toggle_slide_comment_resolved(cid);
        assert!(
            v.slides_extras
                .comments
                .iter()
                .find(|c| c.id == cid)
                .unwrap()
                .resolved
        );

        let saved_pages = v.active_slide_deck().unwrap().pages.len();
        let vid = v
            .save_slide_version_snapshot(Some("评审前快照"), vcx)
            .expect("version saved");
        v.add_slide_page(vcx);
        assert_eq!(v.active_slide_deck().unwrap().pages.len(), saved_pages + 1);
        assert!(v.restore_slide_version(vid, vcx));
        assert_eq!(v.active_slide_deck().unwrap().pages.len(), saved_pages);
        vcx.notify();
    });
    let snap_cv = cx.render_frame().expect("comments & versions drawer");
    assert!(snap_cv.bounds("slides-comments-versions-panel").is_some());
}

#[test]
fn whiteboard_ink_swimlanes_voting_timer_minimap_outline_sync_and_exports() {
    let mut cx = TestAppContext::new(1360.0, 860.0);
    let view = OpenLarkAppView::spawn(&mut cx.app, None);
    cx.mount_root_view(&view);

    view.update(&mut cx.app, |v, vcx| {
        v.switch_module(NavModule::Whiteboard);
        vcx.notify();
    });
    let snap0 = cx.render_frame().expect("whiteboard initial");
    assert!(snap0.bounds("board-extras-topbar").is_some());
    assert!(snap0.bounds("board-minimap").is_some());
    assert!(snap0.bounds("board-tool-pen").is_some());

    // 1. Freehand Ink Drawing (Pen + Highlighter + Erase + Undo)
    view.update(&mut cx.app, |v, vcx| {
        v.wb_begin_ink_stroke(100.0, 100.0, false);
        v.wb_extend_ink_stroke(140.0, 120.0);
        v.wb_extend_ink_stroke(180.0, 130.0);
        v.wb_finish_ink_stroke();

        v.wb_begin_ink_stroke(300.0, 300.0, true);
        v.wb_extend_ink_stroke(360.0, 310.0);
        v.wb_finish_ink_stroke();
        assert_eq!(v.wb_extras.ink_strokes.len(), 2);

        let erased = v.wb_erase_ink_near(305.0, 302.0, 20.0);
        assert_eq!(erased, 1);
        assert_eq!(v.wb_extras.ink_strokes.len(), 1);
        assert!(v.wb_undo_ink_stroke());
        assert!(v.wb_extras.ink_strokes.is_empty());

        // Add one final stroke for rendering & export tests
        v.wb_begin_ink_stroke(50.0, 50.0, false);
        v.wb_extend_ink_stroke(120.0, 90.0);
        v.wb_finish_ink_stroke();
        vcx.notify();
    });

    // 2. Swimlane Containers (Horizontal/Vertical + Add Lane)
    view.update(&mut cx.app, |v, vcx| {
        let sw_id = v.wb_add_swimlane_board(SwimlaneOrientation::Horizontal, vcx);
        assert_eq!(v.wb_extras.swimlanes.len(), 1);
        let lid = v.wb_add_swimlane_lane(sw_id, Some("测试验收"));
        assert!(lid.is_some());
        assert_eq!(v.wb_extras.swimlanes[0].lanes.len(), 3);
        let (w_h, h_h) = v.wb_extras.swimlanes[0].total_size();
        v.wb_toggle_swimlane_orientation(sw_id);
        let (w_v, h_v) = v.wb_extras.swimlanes[0].total_size();
        assert_ne!((w_h, h_h), (w_v, h_v));
        vcx.notify();
    });

    // 3. Brainstorm Voting (budget enforcement) & Countdown Timer
    view.update(&mut cx.app, |v, vcx| {
        v.wb_extras.voting_active = true;
        let first_id = v.active_board_doc().unwrap().nodes[0].id.clone();
        assert!(v.wb_cast_vote(&first_id, vcx));
        assert!(v.wb_cast_vote(&first_id, vcx));
        assert!(v.wb_cast_vote(&first_id, vcx));
        // 4th vote exceeds default budget of 3
        assert!(!v.wb_cast_vote(&first_id, vcx));
        assert_eq!(v.wb_extras.node_vote_count(&first_id), 3);
        assert!(v.wb_revoke_vote(&first_id));
        assert_eq!(v.wb_extras.node_vote_count(&first_id), 2);

        v.wb_timer_set_seconds(120);
        v.wb_extras.timer_running = true;
        v.wb_timer_tick(45);
        assert_eq!(v.wb_extras.timer_remaining_secs, 75);
        assert_eq!(v.wb_extras.format_timer_mm_ss(), "01:15");
        vcx.notify();
    });
    let snap_timer = cx.render_frame().expect("whiteboard timer + votes");
    assert!(snap_timer.bounds("board-countdown-bar").is_some());

    // 4. Minimap bounds include nodes + swimlanes
    {
        let st = view.read(&cx.app);
        let b = st.active_board_doc().unwrap();
        let (_, _, span_w, span_h) = compute_minimap_bounds(&b.nodes, &st.wb_extras.swimlanes);
        assert!(span_w >= 200.0 && span_h >= 160.0);
    }

    // 5. Mindmap Outline Bidirectional Sync (outline -> canvas & canvas -> outline)
    view.update(&mut cx.app, |v, vcx| {
        v.board_mode_mindmap = true;
        v.wb_extras.outline_open = true;
        let root_id = v.active_board_doc().unwrap().nodes[0].id.clone();

        // Add two children via outline
        let c1 = v
            .wb_outline_add_child(&root_id, "架构分层", vcx)
            .expect("child 1 added");
        let c2 = v
            .wb_outline_add_child(&root_id, "同步引擎", vcx)
            .expect("child 2 added");
        assert!(v.wb_outline_rename_node(&c1, "核心架构分层"));
        assert_eq!(
            v.active_board_doc()
                .unwrap()
                .nodes
                .iter()
                .find(|n| n.id == c1)
                .unwrap()
                .label,
            "核心架构分层"
        );

        // Indent c2 under its previous sibling c1 -> canvas edges update!
        assert!(v.wb_outline_indent_node(&c2));
        let rows_ind = build_mindmap_outline_rows(v.active_board_doc().unwrap(), &HashSet::new());
        let r_c2 = rows_ind.iter().find(|r| r.node_id == c2).unwrap();
        assert_eq!(r_c2.parent_id.as_deref(), Some(c1.as_str()));

        // Outdent c2 back under root_id -> canvas edges update!
        assert!(v.wb_outline_outdent_node(&c2));
        let rows_out = build_mindmap_outline_rows(v.active_board_doc().unwrap(), &HashSet::new());
        let r_c2_out = rows_out.iter().find(|r| r.node_id == c2).unwrap();
        assert_eq!(r_c2_out.parent_id.as_deref(), Some(root_id.as_str()));

        // Canvas -> Outline: add node directly on canvas, verify it immediately appears in outline
        v.add_board_node(vcx);
        let canvas_new_id = v.selected_board_node_id.clone().unwrap();
        let rows_after =
            build_mindmap_outline_rows(v.active_board_doc().unwrap(), &HashSet::new());
        assert!(rows_after.iter().any(|r| r.node_id == canvas_new_id));
        vcx.notify();
    });
    let snap_out = cx.render_frame().expect("whiteboard outline drawer");
    assert!(snap_out.bounds("board-outline-drawer").is_some());

    // 6. Mermaid / XMind / SVG Export via `openlark-ooxml::board`
    view.update(&mut cx.app, |v, vcx| {
        let mmd = v.wb_export_mermaid(vcx).expect("mermaid export");
        assert!(mmd.contains("flowchart") || mmd.contains("graph"));

        let xmind_bytes = v.wb_export_xmind(vcx).expect("xmind export");
        assert!(xmind_bytes.len() > 100);
        assert_eq!(&xmind_bytes[0..2], b"PK", "XMind export must be valid ZIP");

        let svg = v.wb_export_svg(vcx).expect("svg export");
        assert!(svg.contains("<svg") && svg.contains("</svg>"));
        vcx.notify();
    });
    let snap_exp = cx.render_frame().expect("whiteboard export preview");
    assert!(snap_exp.bounds("board-export-preview").is_some());
}

#[test]
fn headless_wgpu_scene_only_renders_base_slides_and_whiteboard() {
    let mut host = WgpuWindowHost::new_scene_only(1280, 800, 1.0);
    host.set_clear_color(Color::WHITE);
    let view = OpenLarkAppView::spawn(host.app_mut(), None);
    host.mount_root_view(&view);

    // 1. Base Gantt + Dependency Canvas + Automation Panel
    host.update_entity(&view, |v, vcx| {
        v.switch_module(NavModule::Base);
        v.base_mode = BaseViewMode::Gantt;
        v.base_extras.automation_panel_open = true;
        vcx.notify();
    });
    let _ = host.render_scene();
    assert!(host
        .window()
        .element_bounds(&ElementId::from("base-gantt-dep-canvas"))
        .is_some());

    // 2. Slides Presenter Mode with Laser + Ink + Brand Kit
    host.update_entity(&view, |v, vcx| {
        v.switch_module(NavModule::Slides);
        v.select_brand_kit_preset(1, vcx);
        v.presenter_mode = true;
        v.slides_extras.presenter_tool = PresenterTool::Laser;
        v.record_presenter_laser_point(0.5, 0.5);
        v.begin_presenter_ink_stroke(0.2, 0.2);
        v.extend_presenter_ink_stroke(0.8, 0.8);
        v.finish_presenter_ink_stroke();
        vcx.notify();
    });
    let _ = host.render_scene();
    assert!(host
        .window()
        .element_bounds(&ElementId::from("slides-presenter-annotation-canvas"))
        .is_some());

    // 3. Whiteboard with Swimlanes + Ink + Votes + Timer + Minimap + Outline
    host.update_entity(&view, |v, vcx| {
        v.presenter_mode = false;
        v.switch_module(NavModule::Whiteboard);
        v.wb_add_swimlane_board(SwimlaneOrientation::Horizontal, vcx);
        v.wb_begin_ink_stroke(40.0, 40.0, false);
        v.wb_extend_ink_stroke(180.0, 140.0);
        v.wb_finish_ink_stroke();
        v.wb_timer_set_seconds(180);
        v.wb_extras.outline_open = true;
        vcx.notify();
    });
    let _ = host.render_scene();
    assert!(host
        .window()
        .element_bounds(&ElementId::from("board-minimap"))
        .is_some());
    assert!(host
        .window()
        .element_bounds(&ElementId::from("board-outline-drawer"))
        .is_some());
}
