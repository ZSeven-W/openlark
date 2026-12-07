//! Comprehensive parity tests for OpenPencil integration in OpenLark UI:
//! - Cloud Doc embedded `BlockKind::OpenPencil` (slash menu, templates, Markdown/HTML/DOCX export,
//!   hit-test select, move, text edit, fill change, duplicate/delete, undo/redo, Code/Lint views,
//!   .op import, SVG export, Built-in Harness prompt-to-design)
//! - OpenPencil Studio (`NavModule::Design`) Pro Mode ONLY (layers/pages/variables, vector tools,
//!   inspector Design/Code/Lint, Built-in Harness config, live sync back to Cloud Doc block)
//! - Headless `WgpuWindowHost::new_scene_only` rendering at Desktop (`1280x800`) & Compact (`390x844`).

use jian_platform::SafeAreaInsets;
use jian_ui::{Color, ElementId, Point2D, TestAppContext, WgpuWindowHost};
use openlark_core::model::NavModule;
use openlark_core::openpencil::{
    compute_scene_rects, create_starter_op_doc, OpCodeTarget, OpDocument, OpTemplateKind,
};
use openlark_ui::block_editor::{
    all_slash_menu_items, parse_doc_to_blocks, serialize_blocks_to_markdown, slash_menu_items,
    BlockKind, DocBlock,
};
use openlark_ui::views::openpencil_embed::{
    parse_block_op_doc, serialize_block_op_doc, OpenPencilEmbedViewMode,
};
use openlark_ui::views::openpencil_studio::{OpInspectorTab, OpStudioTool};
use openlark_ui::OpenLarkAppView;

#[test]
fn openpencil_slash_menu_templates_and_markdown_roundtrip() {
    assert_eq!(BlockKind::ALL.len(), 26);
    assert_eq!(BlockKind::RICH_KINDS.len(), 15);
    assert_eq!(slash_menu_items("").len(), 26);
    assert_eq!(all_slash_menu_items("").len(), 26);

    // Search aliases: openpencil, op, design, 设计
    for query in ["openpencil", "op", "design", "设计"] {
        let items = slash_menu_items(query);
        assert!(
            items.iter().any(|i| i.kind == BlockKind::OpenPencil),
            "slash query `{query}` must match BlockKind::OpenPencil"
        );
    }

    // Markdown shortcut ```openpencil -> BlockKind::OpenPencil
    let mut shortcut_blk = DocBlock::new(1, BlockKind::Paragraph, "```openpencil");
    assert_eq!(
        shortcut_blk.try_markdown_shortcut(),
        Some(BlockKind::OpenPencil)
    );
    assert!(OpDocument::from_op_json(&shortcut_blk.text).is_ok());

    // Round-trip all 5 starter templates losslessly through fenced ```openpencil Markdown
    for kind in [
        OpTemplateKind::UiCard,
        OpTemplateKind::MobileScreen,
        OpTemplateKind::LandingHero,
        OpTemplateKind::ArchitectureDiagram,
        OpTemplateKind::ComponentKit,
    ] {
        let orig_doc = create_starter_op_doc(kind);
        let blk = DocBlock::new(10, BlockKind::OpenPencil, serialize_block_op_doc(&orig_doc));
        let md = serialize_blocks_to_markdown(&[blk]);
        assert!(md.starts_with("```openpencil\n"));
        assert!(md.ends_with("\n```"));

        let mut next_id = 100;
        let reparsed = parse_doc_to_blocks(&md, None, &mut next_id);
        assert_eq!(reparsed.len(), 1);
        assert_eq!(reparsed[0].kind, BlockKind::OpenPencil);
        let rt_doc = parse_block_op_doc(&reparsed[0].text);
        assert_eq!(rt_doc.name, orig_doc.name);
        assert_eq!(rt_doc.total_node_count(), orig_doc.total_node_count());
    }
}

#[test]
fn doc_embed_block_editing_code_lint_export_and_harness() {
    let mut cx = TestAppContext::new(1280.0, 900.0);
    let view = OpenLarkAppView::spawn(&mut cx.app, None);
    cx.mount_root_view(&view);

    let mut block_id = 0u64;
    view.update(&mut cx.app, |v, vcx| {
        v.switch_module(NavModule::Doc);
        // Insert via slash command
        let last = v.doc_blocks.last().map(|b| b.id);
        v.insert_block_after(last, BlockKind::Paragraph, None, vcx);
        let bid = v.active_block_id.unwrap();
        v.apply_rich_slash_command(bid, BlockKind::OpenPencil, None, vcx);
        block_id = bid;

        // Apply UiCard starter template
        v.openpencil_block_apply_template(bid, Some(OpTemplateKind::UiCard), vcx);
        let raw = v.doc_blocks.iter().find(|b| b.id == bid).unwrap().text.clone();
        let doc = parse_block_op_doc(&raw);
        let rects = compute_scene_rects(&doc, 0);
        assert!(!rects.is_empty());

        // Hit-test select a text node inside UiCard
        let title_rect = rects
            .iter()
            .find(|r| r.id == "card-title")
            .expect("UiCard must contain card-title");
        let hit = v.openpencil_block_hit_test_click(
            bid,
            title_rect.x + 6.0,
            title_rect.y + 6.0,
            vcx,
        );
        assert!(hit.is_some(), "hit_test should select a node on card-title");

        // Move root frame, edit text, update fill color, duplicate, undo/redo
        let orig_card_x = rects.iter().find(|r| r.id == "card-root").unwrap().x;
        assert!(v.openpencil_block_move_node(bid, "card-root", 30.0, 20.0, true, vcx));
        assert!(v.openpencil_block_update_text(bid, "card-title", "活跃工作空间数", vcx));
        assert!(v.openpencil_block_update_fill(bid, "card-root", "#EEF2FF", vcx));

        let updated_raw = v.doc_blocks.iter().find(|b| b.id == bid).unwrap().text.clone();
        let updated_doc = parse_block_op_doc(&updated_raw);
        let updated_rects = compute_scene_rects(&updated_doc, 0);
        let moved_root = updated_rects.iter().find(|r| r.id == "card-root").unwrap();
        assert!((moved_root.x - (orig_card_x + 30.0)).abs() < 0.5);
        assert_eq!(
            updated_doc.find_node(0, "card-title").unwrap().content.as_deref(),
            Some("活跃工作空间数")
        );
        assert_eq!(moved_root.fill_hex.as_deref(), Some("#EEF2FF"));

        // Verify persistence into snapshot doc_contents Markdown
        let persisted_md = v
            .snapshot
            .doc_contents
            .iter()
            .find(|c| c.doc_id == v.active_doc_id)
            .unwrap()
            .markdown
            .clone();
        assert!(persisted_md.contains("```openpencil"));
        assert!(persisted_md.contains("活跃工作空间数"));

        // Block-local undo & redo
        assert!(v.openpencil_block_undo(bid, vcx));
        let undone_doc = parse_block_op_doc(&v.doc_blocks.iter().find(|b| b.id == bid).unwrap().text);
        let undone_root = compute_scene_rects(&undone_doc, 0)
            .into_iter()
            .find(|r| r.id == "card-root")
            .unwrap();
        assert_ne!(undone_root.fill_hex.as_deref(), Some("#EEF2FF"));
        assert!(v.openpencil_block_redo(bid, vcx));

        // Duplicate & delete selected
        v.openpencil_block_select_node(bid, Some("card-title".to_string()), vcx);
        let dup_id = v.openpencil_block_duplicate_selected(bid, vcx);
        assert!(dup_id.is_some());
        assert!(v.openpencil_block_delete_selected(bid, vcx));

        // Code view across all 4 targets
        for target in [
            OpCodeTarget::HtmlTailwind,
            OpCodeTarget::ReactJsx,
            OpCodeTarget::CssVariables,
            OpCodeTarget::ArkTs,
        ] {
            v.openpencil
                .embed_blocks
                .entry(bid)
                .or_default()
                .code_target = target;
            let code = v.openpencil_block_code(bid);
            assert!(!code.trim().is_empty(), "code target {target:?} must emit code");
        }

        // Lint view + SVG export
        let _issues = v.openpencil_block_lint(bid);
        let svg = v.openpencil_block_export_svg(bid, vcx);
        assert!(svg.contains("<svg") && svg.contains("</svg>"));

        // Import custom .op JSON
        let hero_json = create_starter_op_doc(OpTemplateKind::LandingHero)
            .to_op_json()
            .unwrap();
        v.openpencil_block_import_json(bid, &hero_json, vcx)
            .expect("import .op JSON");
        let after_imp = parse_block_op_doc(&v.doc_blocks.iter().find(|b| b.id == bid).unwrap().text);
        assert_eq!(after_imp.name, "Landing Page Hero");

        // Built-in Harness prompt-to-design generation
        v.openpencil_block_generate_with_harness(bid, "登录卡片", vcx);
        let after_ai = parse_block_op_doc(&v.doc_blocks.iter().find(|b| b.id == bid).unwrap().text);
        assert!(after_ai.total_node_count() >= 4);

        // Doc exports (Markdown, HTML with SVG, DOCX)
        let md_art = v.export_active_doc_markdown(vcx);
        assert!(String::from_utf8_lossy(&md_art.bytes).contains("```openpencil"));
        let html_art = v.export_active_doc_pdf_html(vcx);
        let html_str = String::from_utf8_lossy(&html_art.bytes);
        assert!(html_str.contains("<svg"));
        assert!(html_str.contains("openpencil-embed"));
        let docx_art = v.export_active_doc_docx(vcx).expect("DOCX export");
        assert!(!docx_art.bytes.is_empty());
        vcx.notify();
    });

    // Render Canvas, Code, and Lint views in TestAppContext
    for mode in [
        OpenPencilEmbedViewMode::Canvas,
        OpenPencilEmbedViewMode::Code,
        OpenPencilEmbedViewMode::Lint,
    ] {
        view.update(&mut cx.app, |v, vcx| {
            v.openpencil
                .embed_blocks
                .entry(block_id)
                .or_default()
                .view_mode = mode;
            vcx.notify();
        });
        let snap = cx.render_frame().expect("render doc with OpenPencil block");
        assert!(snap.bounds("workspace-main").is_some());
    }
}

#[test]
fn openpencil_studio_pro_mode_and_doc_block_live_sync() {
    let mut cx = TestAppContext::new(1280.0, 800.0);
    let view = OpenLarkAppView::spawn(&mut cx.app, None);
    cx.mount_root_view(&view);

    // NavModule::Design slug & label verification
    assert_eq!(NavModule::Design.slug(), "design");
    assert_eq!(NavModule::Design.label(), "设计稿");
    assert_eq!(NavModule::from_slug("design"), Some(NavModule::Design));
    assert_eq!(NavModule::from_slug("openpencil"), Some(NavModule::Design));
    assert!(NavModule::SIDEBAR_PRIMARY.contains(&NavModule::Design));

    let mut bid = 0u64;
    view.update(&mut cx.app, |v, vcx| {
        v.switch_module(NavModule::Doc);
        bid = v.insert_openpencil_block(Some(OpTemplateKind::UiCard), false, vcx);
        // Open embedded doc block directly in OpenPencil Studio (Pro Mode)
        v.open_doc_block_in_openpencil_studio(bid, vcx);
        assert_eq!(v.active_module, NavModule::Design);
        assert_eq!(v.openpencil.linked_doc_block, Some((v.active_doc_id, bid)));

        // Edit in Studio: update text, add a shape, save Built-in Harness config, trigger Harness
        assert!(v.studio_update_text("card-title", "Studio 实时同步标题", vcx));
        let new_rect = v.studio_add_shape_at(OpStudioTool::Rect, Point2D::new(420.0, 60.0), vcx);
        assert!(new_rect.is_some());
        v.studio_save_harness_config(
            "http://127.0.0.1:8080/api/ai/harness".to_string(),
            "openlark-pro-design".to_string(),
            String::new(),
            "遵循设计系统变量".to_string(),
            vcx,
        );
        assert_eq!(v.openpencil.harness.model, "openlark-pro-design");

        // Verify live sync back to the Cloud Doc block
        let synced_raw = v.doc_blocks.iter().find(|b| b.id == bid).unwrap().text.clone();
        assert!(synced_raw.contains("Studio 实时同步标题"));

        // Export .op and SVG from Studio
        let op_json = v.studio_export_op(vcx);
        assert!(OpDocument::from_op_json(&op_json).is_ok());
        let svg = v.studio_export_svg(vcx);
        assert!(svg.contains("<svg"));

        // Exercise Built-in Harness refinement in Studio
        let before_count = v.openpencil.doc.total_node_count();
        v.studio_generate_with_builtin_harness("添加一个发布按钮", vcx);
        assert!(v.openpencil.doc.total_node_count() > before_count);

        vcx.notify();
    });

    // Selecting a layer reveals the inspector. A new design starts in canvas view.
    let canvas_only = cx.render_frame().expect("studio before selection");
    assert!(canvas_only.bounds("op-studio-right-rail").is_none());
    let layer = canvas_only.bounds(("op-layer-row", 0usize)).unwrap();
    assert!(cx.click(layer.origin.x + 68.0, layer.origin.y + 14.0));
    // Verify Pro Mode editor renders directly (no beginner/lobby/mode-switcher) across tabs
    for tab in [
        OpInspectorTab::Design,
        OpInspectorTab::Code,
        OpInspectorTab::Lint,
    ] {
        view.update(&mut cx.app, |v, vcx| {
            v.openpencil.right_tab = tab;
            vcx.notify();
        });
        let snap = cx.render_frame().expect("render OpenPencil Studio Pro Mode");
        assert!(snap.bounds("openpencil-studio-root").is_some());
        assert!(snap.bounds("op-studio-topbar").is_some());
        assert!(snap.bounds("op-studio-left-rail").is_some());
        assert!(snap.bounds("op-studio-gpu-canvas").is_some());
        assert!(snap.bounds("op-studio-tool-dock").is_some());
        assert!(snap.bounds("op-studio-right-rail").is_some());
        assert!(snap.bounds("op-studio-harness-box").is_some());
    }

    // Return to Doc via sync button helper
    view.update(&mut cx.app, |v, vcx| {
        v.studio_sync_and_return_to_doc(vcx);
        assert_eq!(v.active_module, NavModule::Doc);
        vcx.notify();
    });
}

#[test]
fn headless_wgpu_scene_only_desktop_and_compact_render() {
    // 1. Desktop (1280x800): Cloud Doc with embedded OpenPencil block + OpenPencil Studio
    let mut desktop_host = WgpuWindowHost::new_scene_only(1280, 800, 1.0);
    desktop_host.set_clear_color(Color::WHITE);
    let view = OpenLarkAppView::spawn(desktop_host.app_mut(), None);
    desktop_host.mount_root_view(&view);

    desktop_host.update_entity(&view, |v, vcx| {
        v.switch_module(NavModule::Doc);
        let bid = v.insert_openpencil_block(Some(OpTemplateKind::ArchitectureDiagram), true, vcx);
        v.openpencil_block_select_node(bid, None, vcx);
        vcx.notify();
    });
    let (doc_scene, _) = desktop_host
        .render_scene()
        .expect("desktop doc with OpenPencil block scene_only render");
    assert!(!doc_scene.is_empty());
    let more = desktop_host
        .window()
        .element_bounds(&ElementId::from("hdr-more-btn"))
        .unwrap();
    assert!(desktop_host.click(Point2D::new(more.origin.x + 12.0, more.origin.y + 12.0)));
    desktop_host.render_scene().expect("show document actions");
    assert!(desktop_host
        .window()
        .element_bounds(&ElementId::from("doc-insert-openpencil-btn"))
        .is_some());
    assert!(desktop_host
        .window()
        .element_bounds(&ElementId::from("workspace-main"))
        .is_some());

    desktop_host.update_entity(&view, |v, vcx| {
        v.switch_module(NavModule::Design);
        v.open_settings(openlark_ui::views::settings::SettingsPage::AiDesign, vcx);
        vcx.notify();
    });
    let (studio_scene, _) = desktop_host
        .render_scene()
        .expect("desktop OpenPencil Studio scene_only render");
    assert!(!studio_scene.is_empty());
    assert!(desktop_host
        .window()
        .element_bounds(&ElementId::from("openpencil-studio-root"))
        .is_some());
    assert!(desktop_host
        .window()
        .element_bounds(&ElementId::from("op-studio-gpu-canvas"))
        .is_some());
    assert!(desktop_host
        .window()
        .element_bounds(&ElementId::from("settings-ai-design"))
        .is_some());

    // 2. Compact Mobile / HarmonyOS (390x844): Doc block + Studio with collapsed drawers
    let mut mobile_host = WgpuWindowHost::new_scene_only(390, 844, 1.0);
    mobile_host.set_clear_color(Color::WHITE);
    let mview = OpenLarkAppView::spawn(mobile_host.app_mut(), None);
    mobile_host.mount_root_view(&mview);

    mobile_host.update_entity(&mview, |v, vcx| {
        v.safe_area = SafeAreaInsets::new(47.0, 0.0, 34.0, 0.0);
        v.switch_module(NavModule::Doc);
        v.insert_openpencil_block(Some(OpTemplateKind::MobileScreen), false, vcx);
        vcx.notify();
    });
    let (doc_compact_scene, _) = mobile_host
        .render_scene()
        .expect("compact doc with OpenPencil block scene_only render");
    assert!(!doc_compact_scene.is_empty());
    assert!(mobile_host
        .window()
        .element_bounds(&ElementId::from("mobile-bottom-tabs"))
        .is_some());

    mobile_host.update_entity(&mview, |v, vcx| {
        v.switch_module(NavModule::Design);
        v.openpencil.compact_left_drawer_open = true;
        vcx.notify();
    });
    let (studio_compact_scene, _) = mobile_host
        .render_scene()
        .expect("compact OpenPencil Studio scene_only render");
    assert!(!studio_compact_scene.is_empty());
    assert!(mobile_host
        .window()
        .element_bounds(&ElementId::from("openpencil-studio-root"))
        .is_some());
    let left_btn = mobile_host
        .window()
        .element_bounds(&ElementId::from("op-compact-left-btn"))
        .expect("compact left drawer button");
    assert!(
        left_btn.size.y >= 44.0,
        "compact drawer toggle must be touch-friendly (>= 44px), got {}",
        left_btn.size.y
    );
    let tool0 = mobile_host
        .window()
        .element_bounds(&ElementId::from(("op-tool-btn", 0usize)))
        .expect("compact tool button 0");
    assert!(
        tool0.size.x >= 44.0 && tool0.size.y >= 44.0,
        "compact tool buttons must be touch-friendly (>= 44px)"
    );
}
