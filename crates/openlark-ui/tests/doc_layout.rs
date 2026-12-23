//! Check the on-screen positions and event routes, including what the vector painter saw.
use jian_ui::{ElementId, Entity, Modifiers, Point2D, Rect, TestAppContext};
use openlark_core::model::NavModule;
use openlark_core::openpencil::OpTemplateKind;
use openlark_ui::block_editor::{all_slash_menu_items, BlockKind, DocBlock};
use openlark_ui::views::op_canvas::get_canvas_geometry;
use openlark_ui::views::openpencil_embed::parse_block_op_doc;
use openlark_ui::OpenLarkAppView;

fn editor(w: f32, h: f32) -> (TestAppContext, Entity<OpenLarkAppView>) {
    let mut cx = TestAppContext::new(w, h);
    cx.bind_keys(OpenLarkAppView::default_keybindings());
    let view = OpenLarkAppView::spawn(&mut cx.app, None);
    cx.mount_root_view(&view);
    view.update(&mut cx.app, |v, vcx| {
        v.switch_module(NavModule::Doc);
        v.doc_blocks = vec![DocBlock::new(10001, BlockKind::Paragraph, "文档正文")];
        v.active_block_id = Some(10001);
        vcx.notify();
    });
    (cx, view)
}

fn click(cx: &mut TestAppContext, id: impl Into<ElementId>) {
    let id = id.into();
    let r = cx
        .window
        .element_bounds(&id)
        .unwrap_or_else(|| panic!("missing {id:?}"));
    assert!(
        cx.click(r.origin.x + r.size.x / 2.0, r.origin.y + r.size.y / 2.0),
        "click {id:?} at {r:?}"
    );
}

fn inside(inner: Rect, outer: Rect) {
    assert!(
        inner.origin.x >= outer.origin.x - 1.0
            && inner.origin.y >= outer.origin.y - 1.0
            && inner.origin.x + inner.size.x <= outer.origin.x + outer.size.x + 1.0
            && inner.origin.y + inner.size.y <= outer.origin.y + outer.size.y + 1.0,
        "{inner:?} outside {outer:?}"
    );
}

#[test]
fn document_starts_below_one_header_even_with_long_titles_and_panes() {
    for (w, share) in [
        (1440.0, false),
        (1260.0, false),
        (1024.0, true),
        (820.0, false),
        (600.0, false),
        (390.0, false),
        (320.0, false),
    ] {
        let (mut cx, view) = editor(w, 740.0);
        view.update(&mut cx.app, |v, vcx| {
            v.snapshot
                .docs
                .iter_mut()
                .find(|d| d.id == v.active_doc_id)
                .unwrap()
                .title =
                "A very long document title · 一份同时包含中文和英文的季度工作计划与项目评审"
                    .repeat(3);
            v.share_drawer_open = share;
            vcx.notify();
        });
        let frame = cx.render_frame().unwrap();
        let hdr = frame
            .bounds(if w < 600.0 {
                "mobile-header"
            } else {
                "openlark-top-header"
            })
            .unwrap();
        assert_eq!(hdr.size.y, 52.0);
        let scroll = frame.bounds("doc-scroll-viewport").unwrap();
        assert_eq!(scroll.origin.y, hdr.origin.y + hdr.size.y + 1.0);
        assert!(frame.bounds("doc-toolbar").is_none() && frame.bounds("doc-extras-bar").is_none());
        for id in [
            "hdr-document",
            "hdr-actions",
            "hdr-share-btn",
            "hdr-comments-btn",
            "hdr-more-btn",
        ] {
            inside(frame.bounds(id).unwrap(), hdr);
        }
        let title = frame.bounds("hdr-doc-title").unwrap();
        assert!(
            title.size.x > 20.0
                && title.origin.x + title.size.x <= frame.bounds("hdr-actions").unwrap().origin.x
        );
        if w >= 1024.0 {
            let sidebar = frame.bounds("openlark-sidebar").unwrap();
            for id in [
                "sb-account-btn",
                "sb-srv-btn",
                "sb-lang-btn",
                "sb-theme-btn",
                "sb-upload-btn",
            ] {
                inside(frame.bounds(id).unwrap(), sidebar);
            }
        }
    }
}

#[test]
fn document_menu_is_anchored_scrollable_and_dismissible_while_editing() {
    let (mut cx, view) = editor(1120.0, 390.0);
    let initial = cx.render_frame().unwrap();
    click(&mut cx, ("doc-blk-body", 0));
    cx.render_frame().unwrap();
    click(&mut cx, "hdr-more-btn");
    let frame = cx.render_frame().unwrap();
    let menu = frame.bounds("doc-more-menu").unwrap();
    inside(menu, Rect::xywh(0.0, 0.0, 1120.0, 390.0));
    assert_eq!(
        initial.bounds("doc-title-editable"),
        frame.bounds("doc-title-editable")
    );
    assert!(cx.scroll(menu.origin.x + 30.0, menu.origin.y + 20.0, 0.0, -500.0));
    let scrolled = cx.render_frame().unwrap();
    inside(scrolled.bounds("doc-files-btn").unwrap(), menu);
    click(&mut cx, "doc-files-btn");
    let files = cx.render_frame().unwrap();
    assert!(files.bounds("doc-exp-md").is_some());
    click(&mut cx, "doc-exp-md");
    assert!(view.read(&cx.app).doc_extras.last_export.is_some());
    cx.render_frame().unwrap();
    click(&mut cx, "hdr-more-btn");
    cx.render_frame().unwrap();
    assert!(cx.key_down("escape", Modifiers::empty()));
    assert!(cx.render_frame().unwrap().bounds("doc-more-menu").is_none());
    click(&mut cx, "hdr-more-btn");
    cx.render_frame().unwrap();
    assert!(cx.click(300.0, 200.0));
    assert!(cx.render_frame().unwrap().bounds("doc-more-menu").is_none());
}

#[test]
fn embedded_design_fits_the_visible_card_and_receives_pointer_events() {
    for w in [1260.0, 640.0, 390.0] {
        let (mut cx, view) = editor(w, 880.0);
        let bid = view.update(&mut cx.app, |v, c| {
            v.insert_openpencil_block(Some(OpTemplateKind::UiCard), false, c)
        });
        let frame = cx.render_frame().unwrap();
        let header = frame.bounds(("op-blk-header", 1)).unwrap();
        assert_eq!(header.size.y, 52.0);
        for name in ["op-blk-more", "op-blk-studio"] {
            inside(frame.bounds((name, 1)).unwrap(), header);
        }
        assert!(frame.bounds(("op-blk-tpl", 1)).is_none());
        let wrap = frame.bounds(("op-blk-canvas-wrap", 1)).unwrap();
        let (bounds, tr) = get_canvas_geometry(&format!("embed-{bid}")).unwrap();
        assert_eq!(
            bounds, wrap,
            "the painter must use the actual viewport width"
        );
        let raw = &view.read(&cx.app).doc_blocks[1].text;
        let nodes = parse_block_op_doc(raw).compute_scene_rects(0);
        for node in &nodes {
            let tl = tr.doc_to_screen(bounds.origin, Point2D::new(node.x, node.y));
            inside(
                Rect::xywh(tl.x, tl.y, node.width * tr.zoom, node.height * tr.zoom),
                wrap,
            );
        }
        let title = nodes.iter().find(|n| n.id == "card-title").unwrap();
        let pt = tr.doc_to_screen(bounds.origin, Point2D::new(title.x + 8.0, title.y + 6.0));
        assert!(cx.click(pt.x, pt.y));
        assert_eq!(
            view.read(&cx.app)
                .openpencil_embed_state(bid)
                .selected_node_id
                .as_deref(),
            Some("card-title")
        );
        cx.render_frame().unwrap();
        click(&mut cx, ("op-blk-more", 1));
        let pop = cx.render_frame().unwrap();
        inside(
            pop.bounds("op-more-menu").unwrap(),
            Rect::xywh(0.0, 0.0, w, 880.0),
        );
        click(&mut cx, ("op-blk-mode", 9));
        assert!(cx
            .render_frame()
            .unwrap()
            .bounds(("op-blk-code-body", 1))
            .is_some());
        click(&mut cx, ("op-blk-back", 1));
        cx.render_frame().unwrap();
        click(&mut cx, ("op-blk-studio", 1));
        let studio = cx.render_frame().unwrap();
        assert_eq!(
            get_canvas_geometry("studio-main").unwrap().0,
            studio.bounds("op-studio-canvas-area").unwrap()
        );
    }
}

#[test]
fn gutter_keeps_block_styles_and_full_insert_catalog_accessible() {
    let (mut cx, view) = editor(1260.0, 700.0);
    cx.render_frame().unwrap();
    click(&mut cx, ("blk-grip", 0));
    cx.render_frame().unwrap();
    click(&mut cx, ("blk-conv", 1));
    assert_eq!(view.read(&cx.app).doc_blocks[0].kind, BlockKind::Heading1);
    cx.render_frame().unwrap();
    click(&mut cx, ("blk-plus", 0));
    let frame = cx.render_frame().unwrap();
    let menu = frame.bounds("doc-slash-menu").unwrap();
    inside(menu, Rect::xywh(0.0, 0.0, 1260.0, 700.0));
    let idx = all_slash_menu_items("")
        .iter()
        .position(|item| item.kind == BlockKind::OpenPencil)
        .unwrap();
    assert!(cx.scroll(menu.origin.x + 20.0, menu.origin.y + 20.0, 0.0, -360.0));
    let scrolled = cx.render_frame().unwrap();
    inside(scrolled.bounds(("slash-item", idx)).unwrap(), menu);
    click(&mut cx, ("slash-item", idx));
    assert_eq!(view.read(&cx.app).doc_blocks[1].kind, BlockKind::OpenPencil);
}

#[test]
fn design_menu_round_trip_keeps_the_doc_position_and_design_payload() {
    let (mut cx, view) = editor(1260.0, 620.0);
    cx.render_frame().unwrap();
    click(&mut cx, "hdr-more-btn");
    cx.render_frame().unwrap();
    click(&mut cx, "doc-insert-openpencil-btn");
    let bid = view.read(&cx.app).active_block_id.unwrap();
    view.update(&mut cx.app, |v, c| {
        let original = v.doc_blocks[1].text.clone();
        v.handle_block_key(bid, "a", "a", Modifiers::empty(), None, c);
        v.handle_block_key(bid, "enter", "", Modifiers::empty(), None, c);
        assert_eq!(v.doc_blocks[1].text, original);
        assert_eq!(v.doc_blocks[2].kind, BlockKind::Paragraph);
        v.main_scroll_y = 126.0;
        c.notify();
    });
    let doc = cx.render_frame().unwrap();
    let position = doc.bounds(("op-blk-header", 1)).unwrap();
    click(&mut cx, ("op-blk-studio", 1));
    let studio = cx.render_frame().unwrap();
    let top = studio.bounds("op-studio-topbar").unwrap();
    inside(studio.bounds("op-top-more").unwrap(), top);
    inside(studio.bounds("op-top-sync-doc").unwrap(), top);
    click(&mut cx, "op-top-more");
    cx.render_frame().unwrap();
    click(&mut cx, "op-top-export-svg");
    assert!(view.read(&cx.app).openpencil.last_svg_export.is_some());
    cx.render_frame().unwrap();
    click(&mut cx, "op-top-sync-doc");
    let restored = cx.render_frame().unwrap();
    assert_eq!(restored.bounds(("op-blk-header", 1)), Some(position));
}

#[test]
fn design_page_switch_resets_zoom_and_locked_previews_stay_read_only() {
    let (mut cx, view) = editor(1260.0, 850.0);
    let bid = view.update(&mut cx.app, |v, c| {
        let bid = v.insert_openpencil_block(Some(OpTemplateKind::UiCard), false, c);
        let mut doc = parse_block_op_doc(&v.doc_blocks[1].text);
        doc.add_page("详情");
        v.doc_blocks[1].text = doc.to_op_json_compact().unwrap();
        c.notify();
        bid
    });
    cx.render_frame().unwrap();
    click(&mut cx, ("op-blk-zin", 1));
    assert!(view.read(&cx.app).openpencil_embed_state(bid).zoom_scale > 1.0);
    cx.render_frame().unwrap();
    click(&mut cx, ("op-blk-pages", 1));
    cx.render_frame().unwrap();
    click(&mut cx, ("op-blk-page", 17));
    let state = view.read(&cx.app).openpencil_embed_state(bid);
    assert_eq!(state.page_idx, 1);
    assert_eq!(state.zoom_scale, 1.0);
    view.update(&mut cx.app, |v, c| {
        v.doc_locked = true;
        c.notify();
    });
    let locked = cx.render_frame().unwrap();
    assert!(locked.bounds(("op-blk-studio", 1)).is_none());
    click(&mut cx, ("op-blk-more", 1));
    let menu = cx.render_frame().unwrap();
    assert!(menu.bounds(("op-blk-tpl", 1)).is_none());
    assert!(menu.bounds(("op-blk-imp", 1)).is_none());
    assert!(menu.bounds(("op-blk-svg", 1)).is_some());
}

#[test]
fn studio_uses_shared_theme_and_returns_to_the_original_sidebar() {
    use jian_kit::ThemeMode;
    let (mut cx, view) = editor(1252.0, 815.0);
    let initial = view
        .read(&cx.app)
        .theme(view.read(&cx.app).layout_profile(&cx.window));
    view.update(&mut cx.app, |v, c| {
        v.titlebar_inset = 34.0;
        v.sidebar_collapsed = false;
        let id = v.insert_openpencil_block(Some(OpTemplateKind::UiCard), false, c);
        v.open_doc_block_in_openpencil_studio(id, c);
    });
    let frame = cx.render_frame().unwrap();
    let st = view.read(&cx.app);
    let theme = st.theme(st.layout_profile(&cx.window));
    assert_eq!(theme.kit.accent, initial.kit.accent);
    assert_eq!(theme.sidebar_bg, initial.sidebar_bg);
    assert_eq!(theme.kit.mode, ThemeMode::Light);
    assert!(frame.bounds("openlark-sidebar").is_none());
    assert!(frame.bounds("op-studio-right-rail").is_none());
    assert_eq!(frame.bounds("op-studio-left-rail").unwrap().size.x, 240.0);
    assert!(frame.bounds("op-layer-toggle").unwrap().origin.x >= 80.0);
    let viewport = frame.bounds("op-studio-canvas-area").unwrap();
    let tools = frame.bounds("op-studio-tool-dock").unwrap();
    let ai = frame.bounds("op-studio-harness-box").unwrap();
    let zoom = frame.bounds("op-studio-status-bar").unwrap();
    inside(tools, viewport);
    inside(ai, viewport);
    inside(zoom, viewport);
    assert!(tools.origin.y + tools.size.y < ai.origin.y);
    let (_, tr) = get_canvas_geometry("studio-main").unwrap();
    let art = &st.openpencil.doc.compute_scene_rects(0)[0];
    let pos = tr.doc_to_screen(viewport.origin, Point2D::new(art.x, art.y));
    assert_eq!(tr.zoom, 1.0);
    assert!(pos.x > ai.origin.x + ai.size.x);
    click(&mut cx, "op-theme");
    assert_eq!(view.read(&cx.app).theme_mode, ThemeMode::Dark);
    cx.render_frame().unwrap();
    click(&mut cx, "op-theme");
    cx.render_frame().unwrap();
    click(&mut cx, "op-layer-toggle");
    assert!(cx
        .render_frame()
        .unwrap()
        .bounds("op-studio-left-rail")
        .is_none());
    click(&mut cx, "op-workspace");
    assert!(cx
        .render_frame()
        .unwrap()
        .bounds("op-workspace-drawer")
        .is_some());
    assert!(cx.click(1090.0, 355.0));
    cx.render_frame().unwrap();
    click(&mut cx, "op-top-sync-doc");
    assert!(cx
        .render_frame()
        .unwrap()
        .bounds("openlark-sidebar")
        .is_some());
}

#[test]
fn studio_layer_tree_and_dock_are_live_and_do_not_edit_underlying_canvas() {
    use openlark_ui::views::openpencil_studio::OpStudioTool;
    let (mut cx, view) = editor(1280.0, 800.0);
    view.update(&mut cx.app, |v, c| {
        v.switch_module(NavModule::Design);
        c.notify();
    });
    let first = cx.render_frame().unwrap();
    assert!(first.bounds(("op-layer-row", 1)).is_some());
    click(&mut cx, ("op-layer-fold", 0));
    assert!(cx
        .render_frame()
        .unwrap()
        .bounds(("op-layer-row", 1))
        .is_none());
    click(&mut cx, ("op-layer-fold", 0));
    cx.render_frame().unwrap();
    click(&mut cx, ("op-layer-row", 0));
    let props = cx.render_frame().unwrap();
    let inspector = props.bounds("op-studio-right-rail").unwrap();
    inside(props.bounds("op-prop-x").unwrap(), inspector);
    inside(props.bounds("op-prop-y").unwrap(), inspector);
    let old = view.read(&cx.app).openpencil.doc.compute_scene_rects(0)[0].x;
    click(&mut cx, ("op-prop-x", 1));
    assert_eq!(
        view.read(&cx.app).openpencil.doc.compute_scene_rects(0)[0].x,
        old + 1.0
    );
    cx.render_frame().unwrap();
    click(&mut cx, "op-top-undo");
    assert_eq!(
        view.read(&cx.app).openpencil.doc.compute_scene_rects(0)[0].x,
        old
    );
    cx.render_frame().unwrap();
    click(&mut cx, "op-close-inspector");
    cx.render_frame().unwrap();
    click(&mut cx, "op-dock-variables");
    assert!(cx
        .render_frame()
        .unwrap()
        .bounds(("op-var-row", 0))
        .is_some());
    let before = view.read(&cx.app).openpencil.doc.total_node_count();
    click(&mut cx, "op-shapes");
    cx.render_frame().unwrap();
    click(&mut cx, ("op-shape", 1));
    assert_eq!(
        view.read(&cx.app).openpencil.active_tool,
        OpStudioTool::Ellipse
    );
    assert_eq!(view.read(&cx.app).openpencil.doc.total_node_count(), before);
    cx.render_frame().unwrap();
    assert!(cx.key_down("v", Modifiers::empty()));
    assert_eq!(
        view.read(&cx.app).openpencil.active_tool,
        OpStudioTool::Select
    );
    click(&mut cx, ("op-suggestion", 0));
    let input = &view.read(&cx.app).openpencil.harness_prompt_input;
    assert!(!input.read(&cx.app).value().is_empty());
    assert_eq!(view.read(&cx.app).openpencil.doc.total_node_count(), before);
}

#[test]
fn metric_card_centering_repairs_legacy_labels_without_overwriting_manual_placement() {
    let template = BlockKind::OpenPencil.default_payload();
    let mut old: serde_json::Value = serde_json::from_str(template).unwrap();
    let button = old["children"][0]["children"][2].as_object_mut().unwrap();
    for prop in ["layout", "alignItems", "justifyContent"] {
        button.remove(prop);
    }
    for json in [template.to_string(), old.to_string()] {
        let nodes = parse_block_op_doc(&json).compute_scene_rects(0);
        let cta = nodes.iter().find(|n| n.id == "card-cta").unwrap();
        let label = nodes.iter().find(|n| n.id == "card-cta-label").unwrap();
        assert!((label.x + label.width / 2.0 - cta.x - cta.width / 2.0).abs() < 0.1);
        assert!((label.y + label.height / 2.0 - cta.y - cta.height / 2.0).abs() < 0.1);
    }
    old["children"][0]["children"][2]["children"][0]["x"] = serde_json::json!(7);
    let manual = parse_block_op_doc(&old.to_string());
    let nodes = manual.compute_scene_rects(0);
    let cta = nodes.iter().find(|n| n.id == "card-cta").unwrap();
    let label = nodes.iter().find(|n| n.id == "card-cta-label").unwrap();
    assert_eq!(label.x, cta.x + 7.0);
}

#[test]
fn control_shortcuts_work_like_command_shortcuts() {
    let (mut cx, view) = editor(1280.0, 800.0);
    view.update(&mut cx.app, |v, vcx| {
        let mut block = DocBlock::new(1, BlockKind::Code, "hello world");
        block.caret = block.text.len();
        v.doc_blocks = vec![block];
        v.active_block_id = Some(1);
        let mut key = |v: &mut OpenLarkAppView, key: &str| {
            v.handle_block_key(1, key, key, Modifiers::CONTROL, None, vcx)
        };
        assert!(key(v, "backspace"));
        assert_eq!(v.doc_blocks[0].text, "hello ");
        assert!(key(v, "enter"));
        assert_eq!(v.doc_blocks[1].kind, BlockKind::Paragraph);
    });
    cx.render_frame().unwrap();
    click(&mut cx, ("doc-blk-body", 1));
    cx.render_frame().unwrap();
    assert!(cx.key_down("2", Modifiers::CONTROL));
    assert_eq!(view.read(&cx.app).active_module, NavModule::Drive);
}
